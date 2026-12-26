//! O vídeo na tela: uma caixa por quadro (`VideoSlot`), que guarda só a última imagem.
//!
//! Quem descomprime chama `VideoSlot::show` de qualquer linha de execução. Isso não refaz a
//! tela: só pede pra ela ser desenhada de novo, e a imagem nova sobe pra placa na hora do
//! desenho. As que chegaram no meio são puladas. Com o quadro fora da vista, a caixa pede
//! uma vez e se cala até alguém desenhar ela.

use std::{
    collections::HashMap,
    fmt,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
        Arc, Mutex, PoisonError,
    },
    time::Instant,
};

use iced::{
    advanced::{
        layout, mouse, renderer,
        widget::{Tree, Widget},
        Layout,
    },
    futures::channel::mpsc,
    wgpu,
    widget::shader::{self, Viewport},
    Element, Length, Rectangle, Size,
};
use iced_wgpu::primitive::Renderer as _;

use super::{bind, extent, quad_pipeline, sampler, texture, watch, Slots, Wake};

/// Uma parte da imagem: os bytes e quantos há de uma linha pra outra.
#[derive(Debug, Clone, Copy)]
pub struct Plane<'a> {
    pub data: &'a [u8],
    pub stride: usize,
}

/// Uma imagem NV12, em BT.709 de faixa limitada, como sai da descompressão. É lida sem
/// copiar, então quem implementa isto guarda os bytes até a última cópia do `Arc` sumir.
pub trait Nv12: Send + Sync + 'static {
    /// Largura e altura. Podem ser ímpares.
    fn size(&self) -> (u32, u32);
    /// O brilho: um byte por ponto.
    fn luma(&self) -> Plane<'_>;
    /// A cor: dois bytes (U e V) pra cada quadrado de 2 por 2 pontos, arredondado pra cima.
    fn chroma(&self) -> Plane<'_>;
}

/// Metade, arredondada pra cima: uma medida ímpar tem a cor do último ponto também.
fn half(side: u32) -> u32 {
    side.div_ceil(2)
}

/// Os bytes dão pra imagem inteira?
fn complete(frame: &dyn Nv12) -> bool {
    let (w, h) = frame.size();
    let enough = |plane: Plane<'_>, row: usize, rows: u32| {
        let before = plane.stride.checked_mul(rows as usize - 1);
        plane.stride >= row && before.is_some_and(|b| plane.data.len() >= b + row)
    };
    w > 0
        && h > 0
        && enough(frame.luma(), w as usize, h)
        && enough(frame.chroma(), half(w) as usize * 2, half(h))
}

type Shown = (u64, Arc<dyn Nv12>);

/// Se a caixa aceita quadros.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Door {
    Open,
    /// O vídeo acabou agora: até esta hora, o que chega é resto dele.
    Resting(Instant),
    Shut,
}

struct Last {
    door: Door,
    shown: Option<Shown>,
}

struct Inner {
    id: u64,
    last: Mutex<Last>,
    /// Chegou um quadro que ainda não foi desenhado, e a tela já sabe.
    waiting: AtomicBool,
    wake: Mutex<mpsc::Sender<Wake>>,
}

/// A caixa do vídeo de alguém. As cópias são a mesma caixa.
#[derive(Clone)]
pub struct VideoSlot(Arc<Inner>);

impl VideoSlot {
    pub(crate) fn new(wake: mpsc::Sender<Wake>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(Arc::new(Inner {
            id: NEXT.fetch_add(1, Relaxed),
            last: Mutex::new(Last {
                door: Door::Open,
                shown: None,
            }),
            waiting: AtomicBool::new(false),
            wake: Mutex::new(wake),
        }))
    }

    /// Mostra esta imagem no lugar da anterior. Uma que não serve (tamanho zero ou bytes
    /// faltando) é ignorada, e devolve `false`.
    ///
    /// Se o quadro saiu da tela, a imagem é boa mas não fica guardada: quem descomprime
    /// ainda pode ter uma na mão quando o vídeo acaba.
    pub fn show(&self, frame: Arc<dyn Nv12>) -> bool {
        if !complete(&*frame) {
            tracing::warn!("quadro de vídeo estragado: {:?}", frame.size());
            return false;
        }
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut last = self.last();
        let takes = match last.door {
            Door::Open => true,
            Door::Resting(until) => until <= Instant::now(),
            Door::Shut => false,
        };
        if takes {
            last.shown = Some((NEXT.fetch_add(1, Relaxed), frame));
            drop(last);
            self.wake();
        }
        true
    }

    pub(crate) fn open(&self) {
        self.last().door = Door::Open;
    }

    /// Volta a aceitar, se estava fechada. O resto de um vídeo que acabou continua de fora.
    pub(crate) fn allow(&self) {
        let mut last = self.last();
        if last.door == Door::Shut {
            last.door = Door::Open;
        }
    }

    /// O vídeo acabou: esvazia, e por um instante não guarda o que ainda vinha dele.
    pub(crate) fn rest(&self, until: Instant) {
        let mut last = self.last();
        (last.door, last.shown) = (Door::Resting(until), None);
    }

    /// Ninguém vai ver: esvazia e não guarda mais nada.
    pub(crate) fn shut(&self) {
        let mut last = self.last();
        (last.door, last.shown) = (Door::Shut, None);
    }

    /// Esvazia: o vídeo parou.
    pub fn clear(&self) {
        self.last().shown = None;
        self.wake();
    }

    pub fn is_empty(&self) -> bool {
        self.last().shown.is_none()
    }

    fn last(&self) -> std::sync::MutexGuard<'_, Last> {
        self.0.last.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(&self) {
        if !self.0.waiting.swap(true, Relaxed) {
            self.say(Wake::Frame);
        }
    }

    fn say(&self, what: Wake) {
        let mut wake = self.0.wake.lock().unwrap_or_else(PoisonError::into_inner);
        // Cheio: já há um pedido na fila, e ele vale pra este também.
        let _ = wake.try_send(what);
    }

    fn take(&self) -> Option<Shown> {
        self.0.waiting.store(false, Relaxed);
        self.last().shown.clone()
    }
}

impl fmt::Debug for VideoSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VideoSlot({})", self.0.id)
    }
}

/// Como a imagem ocupa o espaço dela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Aparece inteira, com preto na sobra.
    Contain,
    /// Enche tudo e corta a sobra.
    Cover,
}

/// Quanto da imagem cabe no espaço, na horizontal e na vertical. Passando de 1, sobra espaço.
fn cover(fit: Fit, image: (u32, u32), space: Size) -> (f32, f32) {
    let wide = space.width / space.height.max(1.0) / (image.0 as f32 / image.1.max(1) as f32);
    let fills = wide >= 1.0;
    match (fit, fills) {
        (Fit::Contain, true) => (wide, 1.0),
        (Fit::Contain, false) => (1.0, 1.0 / wide),
        (Fit::Cover, true) => (1.0, 1.0 / wide),
        (Fit::Cover, false) => (wide, 1.0),
    }
}

/// O vídeo de uma caixa. Ocupa todo o espaço e não recebe cliques.
pub struct Video {
    slot: VideoSlot,
    fit: Fit,
    mirror: bool,
    radius: f32,
}

pub fn video(slot: VideoSlot, fit: Fit) -> Video {
    Video {
        slot,
        fit,
        mirror: false,
        radius: 0.0,
    }
}

impl Video {
    pub fn mirror(mut self, mirror: bool) -> Self {
        self.mirror = mirror;
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Video {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut iced::Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if bounds.width >= 1.0 && bounds.height >= 1.0 && bounds.intersects(viewport) {
            renderer.draw_primitive(
                bounds,
                Drawn {
                    video: self.slot.clone(),
                    fit: self.fit,
                    mirror: self.mirror,
                    radius: self.radius,
                    slot: AtomicU32::new(0),
                },
            );
        }
    }
}

impl<'a, Message: 'a> From<Video> for Element<'a, Message> {
    fn from(video: Video) -> Self {
        Element::new(video)
    }
}

#[derive(Debug)]
struct Drawn {
    video: VideoSlot,
    fit: Fit,
    mirror: bool,
    radius: f32,
    slot: AtomicU32,
}

struct Surface {
    size: (u32, u32),
    /// O número do quadro que está na placa.
    shown: Option<u64>,
    /// As texturas do brilho e da cor. `None` se a placa não aceita esse tamanho.
    planes: Option<Planes>,
    unused: u32,
}

struct Planes {
    luma: wgpu::Texture,
    chroma: wgpu::Texture,
    bind: wgpu::BindGroup,
}

struct Videos {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    slots: Slots<12>,
    surfaces: HashMap<u64, Surface>,
}

/// Quadros da tela que o vídeo de uma caixa que sumiu continua na placa.
const KEEP: u32 = 60;

/// `space` é o tamanho em pontos da tela, e `look`, o canto, o espelho e se há imagem. Numa
/// imagem reduzida, a média de vários pontos evita o serrilhado das letras.
const WGSL: &str = r"
struct Out {
  @builtin(position) pos: vec4f,
  @location(0) at: vec2f,
  @location(1) @interpolate(flat) space: vec4f,
  @location(2) @interpolate(flat) look: vec4f,
  @location(3) @interpolate(flat) image: vec4f,
};
@group(0) @binding(0) var luma: texture_2d<f32>;
@group(0) @binding(1) var chroma: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@vertex fn vs(
  @builtin(vertex_index) i: u32,
  @location(0) space: vec4f, @location(1) look: vec4f, @location(2) image: vec4f,
) -> Out {
  let at = vec2f(f32(i & 1u), f32(i >> 1u));
  return Out(vec4f(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0), at, space, look, image);
}
fn pixel(at: vec2f) -> vec3f {
  let y = 1.16438 * (textureSampleLevel(luma, smp, at, 0.0).r - 0.0627451);
  let c = textureSampleLevel(chroma, smp, at, 0.0).rg - 0.5019608;
  return clamp(vec3f(y + 1.79274 * c.g, y - 0.21325 * c.r - 0.53291 * c.g, y + 2.1124 * c.r),
               vec3f(0.0), vec3f(1.0));
}
@fragment fn fs(o: Out) -> @location(0) vec4f {
  let half_size = o.space.xy * 0.5;
  let radius = min(o.look.x, min(half_size.x, half_size.y));
  let q = abs((o.at - 0.5) * o.space.xy) - half_size + radius;
  let far = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - radius;
  let a = clamp(0.5 - far, 0.0, 1.0);
  var at = (o.at - 0.5) * o.space.zw + 0.5;
  if (any(at < vec2f(0.0)) || any(at > vec2f(1.0)) || o.look.z < 0.5) {
    return output(vec4f(0.0, 0.0, 0.0, a));
  }
  if (o.look.y > 0.5) { at.x = 1.0 - at.x; }
  let step = o.space.zw / o.space.xy;
  let many = clamp(ceil(step * o.image.xy * 0.5), vec2f(1.0), vec2f(4.0));
  var sum = vec3f(0.0);
  for (var y = 0.0; y < many.y; y += 1.0) {
    for (var x = 0.0; x < many.x; x += 1.0) {
      sum += pixel(at + ((vec2f(x, y) + 0.5) / many - 0.5) * step);
    }
  }
  return output(vec4f(sum / (many.x * many.y) * a, a));
}";

impl shader::Pipeline for Videos {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        watch(device);
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
        let (pipeline, layout) = quad_pipeline(
            device,
            format,
            WGSL,
            2,
            &[Slots::<12>::layout(&attributes)],
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );
        Self {
            pipeline,
            layout,
            sampler: sampler(device),
            slots: Slots::default(),
            surfaces: HashMap::new(),
        }
    }

    fn trim(&mut self) {
        self.slots.reset();
        self.surfaces.retain(|_, surface| {
            surface.unused += 1;
            surface.unused < KEEP
        });
    }
}

impl Videos {
    fn surface(&self, device: &wgpu::Device, size: (u32, u32)) -> Surface {
        let copy = wgpu::TextureUsages::COPY_DST;
        let luma = texture(device, size, wgpu::TextureFormat::R8Unorm, copy);
        let small = (half(size.0), half(size.1));
        let chroma = texture(device, small, wgpu::TextureFormat::Rg8Unorm, copy);
        let planes = luma.zip(chroma).map(|(luma, chroma)| Planes {
            bind: bind(device, &self.layout, &[&luma, &chroma], &self.sampler),
            luma,
            chroma,
        });
        if planes.is_none() {
            tracing::error!("a placa de vídeo não aceita uma imagem de {size:?}");
        }
        Surface {
            size,
            shown: None,
            planes,
            unused: 0,
        }
    }
}

impl shader::Primitive for Drawn {
    type Pipeline = Videos;

    fn prepare(
        &self,
        all: &mut Videos,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let space = bounds.size() * viewport.scale_factor();
        let id = self.video.0.id;
        let mut size = (1, 1);
        let mut on = false;
        if let Some((number, frame)) = self.video.take() {
            size = frame.size();
            if all.surfaces.get(&id).is_none_or(|s| s.size != size) {
                let surface = all.surface(device, size);
                if surface.planes.is_none() {
                    self.video.say(Wake::TooBig);
                }
                all.surfaces.insert(id, surface);
            }
            if let Some(surface) = all.surfaces.get_mut(&id) {
                surface.unused = 0;
                on = surface.planes.is_some();
                if surface.shown != Some(number) {
                    surface.shown = Some(number);
                    surface.upload(queue, &*frame);
                }
            }
        }
        let (x, y) = cover(self.fit, size, space);
        let flag = |on: bool| f32::from(u8::from(on));
        let slot = all.slots.push(
            device,
            queue,
            [
                space.width,
                space.height,
                x,
                y,
                self.radius * viewport.scale_factor(),
                flag(self.mirror),
                flag(on),
                0.0,
                size.0 as f32,
                size.1 as f32,
                0.0,
                0.0,
            ],
        );
        self.slot.store(slot, Relaxed);
    }

    fn draw(&self, all: &Videos, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let surface = all.surfaces.get(&self.video.0.id);
        // Sem imagem ainda, fica o que estiver atrás.
        if let Some(planes) = surface.and_then(|s| s.planes.as_ref()) {
            pass.set_pipeline(&all.pipeline);
            pass.set_bind_group(0, &planes.bind, &[]);
            all.slots.draw(pass, self.slot.load(Relaxed));
        }
        true
    }
}

impl Surface {
    fn upload(&self, queue: &wgpu::Queue, frame: &dyn Nv12) {
        let Some(planes) = &self.planes else {
            return;
        };
        let (w, h) = self.size;
        for (texture, plane, width, height) in [
            (&planes.luma, frame.luma(), w, h),
            (&planes.chroma, frame.chroma(), half(w), half(h)),
        ] {
            queue.write_texture(
                texture.as_image_copy(),
                plane.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(plane.stride as u32),
                    rows_per_image: None,
                },
                extent(width, height),
            );
        }
    }
}

/// Uma imagem NV12 em memória comum, com as linhas coladas. Serve pros testes e pra quem
/// não tem um tipo próprio.
#[derive(Debug, Clone)]
pub struct Packed {
    size: (u32, u32),
    data: Vec<u8>,
}

impl Packed {
    /// O brilho e, em seguida, a cor. `None` se faltam bytes.
    pub fn new(width: u32, height: u32, data: Vec<u8>) -> Option<Self> {
        let packed = Self {
            size: (width, height),
            data,
        };
        let luma = (width as usize).checked_mul(height as usize)?;
        (packed.data.len() >= luma && complete(&packed)).then_some(packed)
    }
}

impl Nv12 for Packed {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn luma(&self) -> Plane<'_> {
        Plane {
            data: &self.data,
            stride: self.size.0 as usize,
        }
    }

    fn chroma(&self) -> Plane<'_> {
        let luma = self.size.0 as usize * self.size.1 as usize;
        Plane {
            data: &self.data[luma..],
            stride: half(self.size.0) as usize * 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(width: u32, height: u32) -> Option<Packed> {
        let color = half(width) as usize * half(height) as usize * 2;
        Packed::new(width, height, vec![128; (width * height) as usize + color])
    }

    fn slot() -> (VideoSlot, mpsc::Receiver<Wake>) {
        let (to, from) = mpsc::channel(4);
        (VideoSlot::new(to), from)
    }

    fn asked(from: &mut mpsc::Receiver<Wake>) -> usize {
        std::iter::from_fn(|| from.try_recv().ok()).count()
    }

    #[test]
    fn medida_impar_serve_e_zero_ou_bytes_faltando_nao() {
        assert!(gray(3, 5).is_some());
        assert!(gray(1, 1).is_some());
        assert!(gray(0, 10).is_none());
        assert!(gray(10, 0).is_none());
        assert!(Packed::new(4, 4, vec![0; 23]).is_none());
        assert!(Packed::new(u32::MAX, u32::MAX, vec![0; 9]).is_none());
    }

    struct Broken;
    impl Nv12 for Broken {
        fn size(&self) -> (u32, u32) {
            (64, 64)
        }
        fn luma(&self) -> Plane<'_> {
            Plane {
                data: &[0; 10],
                stride: 64,
            }
        }
        fn chroma(&self) -> Plane<'_> {
            self.luma()
        }
    }

    #[test]
    fn quadro_estragado_fica_de_fora_e_o_anterior_continua() {
        let (slot, _from) = slot();
        assert!(slot.show(Arc::new(gray(4, 4).unwrap())));
        assert!(!slot.show(Arc::new(Broken)));
        assert_eq!(slot.take().unwrap().1.size(), (4, 4));
    }

    #[test]
    fn varios_quadros_antes_do_desenho_pedem_uma_vez_so_e_vale_o_ultimo() {
        let (slot, mut from) = slot();
        for width in [2, 4, 6] {
            slot.show(Arc::new(gray(width, 2).unwrap()));
        }
        assert_eq!(asked(&mut from), 1);
        assert_eq!(slot.take().unwrap().1.size(), (6, 2));
        // Desenhado: o próximo pede de novo.
        slot.show(Arc::new(gray(8, 2).unwrap()));
        assert_eq!(asked(&mut from), 1);
    }

    #[test]
    fn a_caixa_guarda_um_quadro_so_e_esvaziada_solta_ele() {
        let (slot, _from) = slot();
        let (one, two) = (Arc::new(gray(2, 2).unwrap()), Arc::new(gray(2, 2).unwrap()));
        slot.show(one.clone());
        slot.show(two.clone());
        assert_eq!((Arc::strong_count(&one), Arc::strong_count(&two)), (1, 2));
        slot.clear();
        assert_eq!(Arc::strong_count(&two), 1);
    }

    #[test]
    fn fora_da_tela_a_caixa_nao_guarda_nada_e_isso_nao_e_quadro_estragado() {
        let (slot, _from) = slot();
        slot.show(Arc::new(gray(2, 2).unwrap()));
        slot.shut();
        assert!(slot.is_empty());
        let late = Arc::new(gray(2, 2).unwrap());
        // `false` diria pro programa que este PC não abre o vídeo da pessoa.
        assert!(slot.show(late.clone()));
        assert_eq!(Arc::strong_count(&late), 1);
        slot.allow();
        assert!(slot.is_empty());
        slot.show(late.clone());
        assert!(!slot.is_empty());

        // O vídeo acabou: o resto dele fica de fora, e o começo de outro entra.
        slot.rest(Instant::now() + std::time::Duration::from_secs(60));
        slot.allow();
        assert!(slot.show(late.clone()) && slot.is_empty());
        slot.open();
        assert!(slot.show(late.clone()) && !slot.is_empty());
        slot.rest(Instant::now());
        assert!(slot.show(late) && !slot.is_empty());
    }

    #[test]
    fn quadros_de_outra_linha_de_execucao_chegam() {
        let (slot, mut from) = slot();
        let other = slot.clone();
        let work = std::thread::spawn(move || {
            for _ in 0..200 {
                other.show(Arc::new(gray(16, 9).unwrap()));
            }
        });
        work.join().unwrap();
        assert_eq!(asked(&mut from), 1);
        assert!(slot.take().is_some());
    }

    #[test]
    fn a_proporcao_do_video_nunca_muda() {
        let wide = Size::new(200.0, 100.0);
        // Um vídeo quadrado num espaço largo: inteiro, sobra metade; cheio, corta metade.
        assert_eq!(cover(Fit::Contain, (10, 10), wide), (2.0, 1.0));
        assert_eq!(cover(Fit::Cover, (10, 10), wide), (1.0, 0.5));
        assert_eq!(cover(Fit::Contain, (40, 10), wide), (1.0, 2.0));
        assert_eq!(cover(Fit::Cover, (40, 10), wide), (0.5, 1.0));
        assert_eq!(cover(Fit::Contain, (20, 10), wide), (1.0, 1.0));
    }
}
