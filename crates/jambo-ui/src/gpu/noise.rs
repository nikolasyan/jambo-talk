//! O fundo que se mexe devagar e segue o mouse, com as cores do Jambo.
//!
//! É calculado numa imagem pequena, como na v0.1.3, e esticado na tela: as formas são
//! borradas, e assim custa uma fração do que custaria ponto a ponto.

use std::time::{Duration, Instant};

use iced::{
    advanced::{
        layout, mouse, renderer,
        widget::{tree, Tree, Widget},
        Clipboard, Layout, Shell,
    },
    wgpu,
    widget::shader::{self, Viewport},
    window, Element, Event, Length, Rectangle, Size,
};
use iced_wgpu::primitive::Renderer as _;

use super::{bind, quad_pipeline, sampler, texture, watch, Slots};

const EVERY: Duration = Duration::from_millis(33);

/// O fundo de uma tela. Ocupa todo o espaço e não recebe cliques.
pub struct Noise {
    still: bool,
}

/// Com `still`, fica parado no mesmo desenho e não pede pra redesenhar.
pub fn noise(still: bool) -> Noise {
    Noise { still }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    x: f32,
    y: f32,
    hover: f32,
}

struct State {
    start: Instant,
    now: Instant,
    mouse: Look,
    /// Vai atrás do mouse aos poucos.
    eased: Look,
}

/// Aparência de quem acabou de abrir. O começo do movimento é sempre o mesmo.
const START: f32 = 40.0;

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Noise {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let middle = Look {
            x: 0.5,
            y: 0.5,
            hover: 0.0,
        };
        let now = Instant::now();
        tree::State::new(State {
            start: now,
            now,
            mouse: middle,
            eased: middle,
        })
    }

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

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let state: &mut State = tree.state.downcast_mut();
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        if self.still {
            return;
        }
        let bounds = layout.bounds();
        match cursor.position().filter(|p| bounds.contains(*p)) {
            Some(p) => {
                state.mouse = Look {
                    x: (p.x - bounds.x) / bounds.width,
                    y: 1.0 - (p.y - bounds.y) / bounds.height,
                    hover: 1.0,
                }
            }
            None => state.mouse.hover = 0.0,
        }
        let since = now.saturating_duration_since(state.now);
        if since >= EVERY - Duration::from_millis(3) {
            state.now = *now;
            // O mesmo passo da v0.1.3 a cada 1/30 s, sem depender de quantos vieram.
            let steps = (since.as_secs_f32() * 30.0).min(30.0);
            let follow =
                |from: f32, to: f32, part: f32| to + (from - to) * (1.0_f32 - part).powf(steps);
            let (eased, mouse) = (&mut state.eased, state.mouse);
            eased.x = follow(eased.x, mouse.x, 0.07);
            eased.y = follow(eased.y, mouse.y, 0.07);
            eased.hover = follow(eased.hover, mouse.hover, 0.05);
        }
        shell.request_redraw_at(state.now + EVERY);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let state: &State = tree.state.downcast_ref();
        let (secs, look) = if self.still {
            (
                START,
                Look {
                    hover: 0.0,
                    ..state.mouse
                },
            )
        } else {
            let secs = state.now.saturating_duration_since(state.start);
            (START + secs.as_secs_f32(), state.eased)
        };
        renderer.draw_primitive(layout.bounds(), Drawn { secs, look });
    }
}

impl<'a, Message: 'a> From<Noise> for Element<'a, Message> {
    fn from(noise: Noise) -> Self {
        Element::new(noise)
    }
}

#[derive(Debug)]
struct Drawn {
    secs: f32,
    look: Look,
}

/// Num alvo intermediário, sem conversão nenhuma.
const TARGET: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

struct Pipeline {
    paint: wgpu::RenderPipeline,
    show: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    slots: Slots<8>,
    /// A imagem pequena, com o que está pintado nela.
    image: Option<Small>,
}

struct Small {
    size: (u32, u32),
    texture: wgpu::Texture,
    bind: wgpu::BindGroup,
    shown: Option<(f32, Look)>,
}

const PAINT: &str = r"
struct Out {
  @builtin(position) pos: vec4f,
  @location(0) at: vec2f,
  @location(1) @interpolate(flat) a: vec4f,
  @location(2) @interpolate(flat) b: vec4f,
};
@vertex fn vs(@builtin(vertex_index) i: u32, @location(0) a: vec4f, @location(1) b: vec4f) -> Out {
  let at = vec2f(f32(i & 1u), f32(i >> 1u));
  return Out(vec4f(at * 2.0 - 1.0, 0.0, 1.0), at, a, b);
}
fn h(p: vec2f) -> f32 { return fract(sin(dot(p, vec2f(127.1, 311.7))) * 43758.5453); }
fn n(p: vec2f) -> f32 {
  let i = floor(p);
  let g = fract(p);
  let f = g * g * (3.0 - 2.0 * g);
  return mix(mix(h(i), h(i + vec2f(1.0, 0.0)), f.x),
             mix(h(i + vec2f(0.0, 1.0)), h(i + vec2f(1.0, 1.0)), f.x), f.y);
}
fn fbm(p: vec2f) -> f32 { return 0.5 * n(p) + 0.25 * n(p * 2.03 + 1.7) + 0.125 * n(p * 4.1 + 9.2); }
@fragment fn fs(o: Out) -> @location(0) vec4f {
  let size = o.a.xy;
  let time = o.a.z;
  let hover = o.a.w;
  let asp = vec2f(size.x / size.y, 1.0);
  let p = o.at * asp;
  let t = time * 0.05;
  let m = o.b.xy * asp;
  let d = p - m;
  let near = exp(-dot(d, d) / 0.06);
  let w = fbm(p * 2.4 + 1.8 * fbm(p * 1.7 + vec2f(t, -t * 0.7) - d * near * 1.4 * hover) + vec2f(t * 0.6, -t));
  var col = vec3f(0.024, 0.012, 0.02) + (w - 0.5) * vec3f(0.07, 0.04, 0.055);
  let pink = vec3f(1.0, 0.36, 0.49);
  let red = vec3f(0.64, 0.07, 0.18);
  let leaf = vec3f(0.31, 0.85, 0.56);
  for (var i = 0; i < 4; i++) {
    let fi = f32(i);
    var c = vec2f(0.5 + 0.4 * sin(time * 0.05 * (1.0 + fi * 0.2) + fi * 2.1),
                  0.5 + 0.34 * cos(time * 0.043 * (1.0 + fi * 0.15) + fi * 1.3)) * asp;
    c = mix(c, m, 0.18 + 0.04 * fi);
    let r = 0.2 + 0.08 * sin(fi * 1.7 + time * 0.08);
    let e = p - c;
    let g = exp(-dot(e, e) / (r * r));
    var hue = pink;
    if (i == 2) { hue = leaf * 0.5; }
    if (i == 1) { hue = red; }
    col += hue * g * 0.12 * (0.7 + 0.6 * w);
  }
  col += pink * near * hover * 0.16 * (0.6 + w);
  col += (h(o.pos.xy + fract(time * 3.7) * 91.0) - 0.5) * 0.03;
  let vig = 1.0 - smoothstep(0.3, 1.3, length((o.at - 0.5) * vec2f(1.1, 1.0)));
  col *= mix(0.6, 1.0, vig);
  return output(vec4f(clamp(col, vec3f(0.0), vec3f(1.0)), 1.0));
}";

const SHOW: &str = r"
struct Out { @builtin(position) pos: vec4f, @location(0) at: vec2f };
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@vertex fn vs(@builtin(vertex_index) i: u32) -> Out {
  let at = vec2f(f32(i & 1u), f32(i >> 1u));
  return Out(vec4f(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0), at);
}
@fragment fn fs(o: Out) -> @location(0) vec4f {
  return output(textureSample(image, smp, o.at));
}";

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        watch(device);
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4];
        let slots = [Slots::<8>::layout(&attributes)];
        let replace = wgpu::BlendState::REPLACE;
        let (paint, _) = quad_pipeline(device, TARGET, PAINT, 0, &slots, replace);
        let (show, layout) = quad_pipeline(device, format, SHOW, 1, &[], replace);
        Self {
            paint,
            show,
            layout,
            sampler: sampler(device),
            slots: Slots::default(),
            image: None,
        }
    }

    fn trim(&mut self) {
        self.slots.reset();
    }
}

/// Metade da tela, até 640 de largura.
fn small(bounds: &Rectangle) -> (u32, u32) {
    let scale = 0.5_f32.min(640.0 / bounds.width.max(1.0));
    let side = |v: f32| (v * scale).round().clamp(64.0, 2048.0) as u32;
    (side(bounds.width), side(bounds.height))
}

impl shader::Primitive for Drawn {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        all: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _: &Viewport,
    ) {
        let size = small(bounds);
        if all.image.as_ref().is_none_or(|i| i.size != size) {
            let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
            all.image = texture(device, size, TARGET, usage).map(|texture| Small {
                size,
                bind: bind(device, &all.layout, &[&texture], &all.sampler),
                texture,
                shown: None,
            });
        }
        let Some(image) = &mut all.image else {
            return;
        };
        if image.shown == Some((self.secs, self.look)) {
            return;
        }
        image.shown = Some((self.secs, self.look));
        let Look { x, y, hover } = self.look;
        let (w, h) = (size.0 as f32, size.1 as f32);
        let values = [w, h, self.secs, hover, x, y, 0.0, 0.0];
        let slot = all.slots.push(device, queue, values);
        let view = image
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fundo"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&all.paint);
            all.slots.draw(&mut pass, slot);
        }
        queue.submit([encoder.finish()]);
    }

    fn draw(&self, all: &Pipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        if let Some(image) = &all.image {
            pass.set_pipeline(&all.show);
            pass.set_bind_group(0, &image.bind, &[]);
            pass.draw(0..4, 0..1);
        }
        true
    }
}
