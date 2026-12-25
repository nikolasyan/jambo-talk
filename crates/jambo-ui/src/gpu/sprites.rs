//! Desenhos e fotos na tela. Cada um é uma imagem feita uma vez, no tamanho exato, e
//! mostrada com cor, giro, corte e transparência próprios.

use std::{
    collections::HashMap,
    fmt,
    hash::{Hash, Hasher},
    sync::{
        atomic::{AtomicU32, AtomicU64, Ordering::Relaxed},
        Arc,
    },
};

use iced::{
    wgpu,
    widget::shader::{self, Viewport},
    Color, Rectangle,
};
use iced_wgpu::primitive::Renderer as _;

use super::{bind, extent, quad_pipeline, sampler, texture, watch, Slots};
use crate::art::{self, Picture};

/// Uma imagem pronta que veio de fora: foto de alguém ou miniatura de uma tela.
#[derive(Clone)]
pub struct Photo(Arc<Pixels>);

struct Pixels {
    id: u64,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Photo {
    /// Os pontos em RGBA, linha por linha, de cima pra baixo. `None` se a quantidade não
    /// bate com o tamanho.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let size = u128::from(width) * u128::from(height) * 4;
        (size > 0 && size == rgba.len() as u128).then(|| {
            Self(Arc::new(Pixels {
                id: NEXT.fetch_add(1, Relaxed),
                width,
                height,
                rgba,
            }))
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.0.width, self.0.height)
    }

    /// Reduz pro tamanho da tela pela média dos pontos, cobrindo tudo e cortando a sobra. As
    /// cores saem já multiplicadas pela transparência.
    fn fit(&self, width: u32, height: u32) -> Vec<u8> {
        let from = &self.0;
        let (w, h) = (from.width as f32, from.height as f32);
        let step = (w / width as f32).min(h / height as f32);
        let left = (w - step * width as f32) / 2.0;
        let top = (h - step * height as f32) / 2.0;
        // Do ponto `at` da saída, que pontos da foto entram na média.
        let span = |at: u32, start: f32, max: u32| {
            let first = start + step * at as f32;
            let last = (first + step).ceil().max(1.0) as u32;
            let first = (first.max(0.0) as u32).min(max - 1);
            first..last.clamp(first + 1, max)
        };
        let mut out = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            let rows = span(y, top, from.height);
            for x in 0..width {
                let columns = span(x, left, from.width);
                let mut sum = [0_u32; 4];
                let mut count = 0;
                for row in rows.clone() {
                    for column in columns.clone() {
                        let i = (row as usize * from.width as usize + column as usize) * 4;
                        let p = &from.rgba[i..i + 4];
                        let a = u32::from(p[3]);
                        for c in 0..3 {
                            sum[c] += u32::from(p[c]) * a / 255;
                        }
                        sum[3] += a;
                        count += 1;
                    }
                }
                out.extend(sum.map(|v| (v / count) as u8));
            }
        }
        out
    }
}

impl fmt::Debug for Photo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Photo({}x{})", self.0.width, self.0.height)
    }
}

/// A mesma foto, e não uma igual.
impl PartialEq for Photo {
    fn eq(&self, other: &Self) -> bool {
        self.0.id == other.0.id
    }
}

impl Eq for Photo {}

impl Hash for Photo {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.id.hash(state);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    Picture(Picture),
    Photo(Photo),
}

#[derive(Debug, Clone)]
pub struct Sprite {
    pub source: Source,
    /// Pinta o desenho inteiro desta cor. Sem ela, as cores são as do desenho.
    pub tint: Option<Color>,
    pub opacity: f32,
    /// Em radianos, no sentido do relógio.
    pub turn: f32,
    /// Corta em círculo.
    pub round: bool,
    /// Raio dos cantos de cima e dos de baixo. Não vale pra quem está girando.
    pub corners: (f32, f32),
    /// Sem vida: quase cinza e mais escuro.
    pub dim: bool,
    /// Que parte da altura aparece, de 0 a 1.
    pub rows: (f32, f32),
    /// Pedaço da imagem mostrado, na horizontal: onde começa e quanto. Passando do fim,
    /// recomeça.
    pub across: (f32, f32),
    /// Largura em que a imagem é feita, quando ela é mostrada em vários tamanhos.
    pub drawn_at: Option<f32>,
}

impl Sprite {
    pub fn new(source: Source) -> Self {
        Self {
            source,
            tint: None,
            opacity: 1.0,
            turn: 0.0,
            round: false,
            corners: (0.0, 0.0),
            dim: false,
            rows: (0.0, 1.0),
            across: (0.0, 1.0),
            drawn_at: None,
        }
    }

    pub fn picture(picture: Picture) -> Self {
        Self::new(Source::Picture(picture))
    }

    /// Girando, os cantos passam da medida: o pedaço da tela cresce até caber qualquer giro.
    fn room(&self) -> f32 {
        if self.turn == 0.0 {
            1.0
        } else {
            std::f32::consts::SQRT_2
        }
    }

    pub fn draw(self, renderer: &mut iced::Renderer, bounds: Rectangle) {
        if bounds.width > 0.0 && bounds.height > 0.0 && self.opacity > 0.0 {
            renderer.draw_primitive(
                resized(bounds, self.room()),
                Drawn {
                    sprite: self,
                    slot: AtomicU32::new(0),
                    size: AtomicU64::new(0),
                },
            );
        }
    }
}

/// O mesmo centro, `by` vezes o tamanho.
fn resized(area: Rectangle, by: f32) -> Rectangle {
    let (width, height) = (area.width * by, area.height * by);
    Rectangle {
        x: area.center_x() - width / 2.0,
        y: area.center_y() - height / 2.0,
        width,
        height,
    }
}

/// Um desenho num quadro da tela.
#[derive(Debug)]
struct Drawn {
    sprite: Sprite,
    slot: AtomicU32,
    /// Largura e altura da imagem usada.
    size: AtomicU64,
}

type Key = (Source, u32, u32);

struct Image {
    bind: wgpu::BindGroup,
    unused: u32,
}

struct Sprites {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    slots: Slots<20>,
    images: HashMap<Key, Option<Image>>,
}

/// Quadros que uma imagem fora de uso continua guardada.
const KEEP: u32 = 240;

const WGSL: &str = r"
struct Out {
  @builtin(position) pos: vec4f,
  @location(0) at: vec2f,
  @location(1) @interpolate(flat) tint: vec4f,
  @location(2) @interpolate(flat) look: vec4f,
  @location(3) @interpolate(flat) part: vec4f,
  @location(4) @interpolate(flat) extra: vec4f,
};
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@vertex fn vs(
  @builtin(vertex_index) i: u32,
  @location(0) quad: vec4f, @location(1) tint: vec4f,
  @location(2) look: vec4f, @location(3) part: vec4f, @location(4) extra: vec4f,
) -> Out {
  let at = vec2f(f32(i & 1u), f32(i >> 1u));
  let p = mix(quad.xy, quad.zw, at);
  return Out(vec4f(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0), (at - 0.5) * extra.x + 0.5, tint, look, part, extra);
}
@fragment fn fs(o: Out) -> @location(0) vec4f {
  let q = o.at - 0.5;
  let edge = fwidth(length(q));
  // Os cantos, numa medida em que a altura vale 1.
  let half = vec2f(o.extra.w, 1.0) * 0.5;
  let curve = select(o.extra.z, o.extra.y, q.y < 0.0);
  let away = abs(q) * vec2f(o.extra.w, 1.0) - half + curve;
  let beyond = length(max(away, vec2f(0.0))) - curve;
  let soft = fwidth(q.y);
  let c = cos(o.look.x);
  let s = sin(o.look.x);
  let r = vec2f(c * q.x + s * q.y, c * q.y - s * q.x) + 0.5;
  let inside = all(r >= vec2f(0.0)) && all(r <= vec2f(1.0));
  let u = o.part.z + r.x * o.part.w;
  var color = textureSampleLevel(image, smp, vec2f(select(u, fract(u), o.part.w != 1.0), r.y), 0.0);
  if (o.look.w > 0.5) { color = vec4f(o.tint.rgb, 1.0) * color.a; }
  if (o.look.z > 0.5) {
    let gray = dot(color.rgb, vec3f(0.2126, 0.7152, 0.0722));
    color = vec4f(mix(vec3f(gray), color.rgb, 0.3) * 0.7, color.a);
  }
  var a = o.tint.a;
  if (o.look.y > 0.5) { a *= 1.0 - smoothstep(0.5 - edge, 0.5, length(q)); }
  if (curve > 0.0 && all(away > vec2f(0.0))) { a *= 1.0 - smoothstep(-soft, 0.0, beyond); }
  if (!inside || o.at.y < o.part.x || o.at.y > o.part.y) { a = 0.0; }
  return output(color * a);
}";

impl shader::Pipeline for Sprites {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        watch(device);
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4
        ];
        let (pipeline, layout) = quad_pipeline(
            device,
            format,
            WGSL,
            1,
            &[Slots::<20>::layout(&attributes)],
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );
        Self {
            pipeline,
            layout,
            sampler: sampler(device),
            slots: Slots::default(),
            images: HashMap::new(),
        }
    }

    fn trim(&mut self) {
        self.slots.reset();
        self.images.retain(|_, image| {
            image.as_mut().is_none_or(|image| {
                image.unused += 1;
                image.unused < KEEP
            })
        });
    }
}

impl Sprites {
    fn image(&self, device: &wgpu::Device, queue: &wgpu::Queue, key: &Key) -> Option<Image> {
        let (source, width, height) = key;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let size = (*width, *height);
        let texture = texture(device, size, format, wgpu::TextureUsages::COPY_DST)?;
        let data = match source {
            Source::Picture(picture) => art::draw(*picture, *width, *height)?.take(),
            Source::Photo(photo) => photo.fit(*width, *height),
        };
        queue.write_texture(
            texture.as_image_copy(),
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            extent(*width, *height),
        );
        Some(Image {
            bind: bind(device, &self.layout, &[&texture], &self.sampler),
            unused: 0,
        })
    }
}

impl Drawn {
    fn key(&self, width: u32, height: u32) -> Key {
        (self.sprite.source.clone(), width, height)
    }
}

impl shader::Primitive for Drawn {
    type Pipeline = Sprites;

    fn prepare(
        &self,
        all: &mut Sprites,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let s = &self.sprite;
        let scale = viewport.scale_factor();
        let shown = resized(*bounds * scale, 1.0 / s.room());
        let wide = s.drawn_at.map_or(shown.width, |w| w * scale) / s.across.1;
        let tall = match &s.source {
            Source::Picture(picture) => art::height_for(*picture, wide),
            Source::Photo(_) => shown.height,
        };
        let (width, height) = (wide.round().max(1.0) as u32, tall.round().max(1.0) as u32);
        self.size
            .store(u64::from(width) << 32 | u64::from(height), Relaxed);
        let key = self.key(width, height);
        if let Some(Some(image)) = all.images.get_mut(&key) {
            image.unused = 0;
        } else if !all.images.contains_key(&key) {
            let image = all.image(device, queue, &key);
            if image.is_none() {
                tracing::warn!("desenho {:?} não cabe em {width}x{height}", s.source);
            }
            all.images.insert(key, image);
        }
        // Parado e no tamanho certo, cada ponto do desenho cai num ponto da tela.
        let whole = s.drawn_at.is_none() && s.turn == 0.0 && s.across == (0.0, 1.0);
        let quad = if whole {
            let left = (shown.x.round() - shown.x) / shown.width;
            let top = (shown.y.round() - shown.y) / shown.height;
            let right = left + width as f32 / shown.width;
            [left, top, right, top + height as f32 / shown.height]
        } else {
            [0.0, 0.0, 1.0, 1.0]
        };
        let flag = |on: bool| f32::from(u8::from(on));
        let tint = s.tint.unwrap_or(Color::WHITE);
        let slot = all.slots.push(
            device,
            queue,
            [
                quad[0],
                quad[1],
                quad[2],
                quad[3],
                tint.r,
                tint.g,
                tint.b,
                tint.a * s.opacity,
                s.turn,
                flag(s.round),
                flag(s.dim),
                flag(s.tint.is_some()),
                s.rows.0,
                s.rows.1,
                s.across.0,
                s.across.1,
                s.room(),
                s.corners.0 / bounds.height,
                s.corners.1 / bounds.height,
                bounds.width / bounds.height,
            ],
        );
        self.slot.store(slot, Relaxed);
    }

    fn draw(&self, all: &Sprites, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let size = self.size.load(Relaxed);
        let key = self.key((size >> 32) as u32, size as u32);
        if let Some(Some(image)) = all.images.get(&key) {
            pass.set_pipeline(&all.pipeline);
            pass.set_bind_group(0, &image.bind, &[]);
            all.slots.draw(pass, self.slot.load(Relaxed));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foto_com_medida_que_nao_bate_nao_entra() {
        assert!(Photo::new(2, 2, vec![0; 16]).is_some());
        assert!(Photo::new(2, 2, vec![0; 15]).is_none());
        assert!(Photo::new(0, 0, Vec::new()).is_none());
        assert!(Photo::new(u32::MAX, u32::MAX, vec![0; 4]).is_none());
    }

    #[test]
    fn foto_reduz_pela_media_e_corta_a_sobra_no_meio() {
        // 4 por 2: a coluna de fora de cada lado é branca e sobra.
        let row = [255, 0, 100, 255_u8].map(|v| [v, v, v, 255]).concat();
        let photo = Photo::new(4, 2, [row.clone(), row].concat()).unwrap();
        assert_eq!(photo.fit(1, 1), [50, 50, 50, 255]);
        assert_eq!(photo.fit(2, 2)[..8], [0, 0, 0, 255, 100, 100, 100, 255]);
        // Aumentar também dá, sem sair da foto.
        assert_eq!(photo.fit(9, 9).len(), 9 * 9 * 4);
        assert_eq!(photo.fit(50, 1).len(), 200);
    }
}
