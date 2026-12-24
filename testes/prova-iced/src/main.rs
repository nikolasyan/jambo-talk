//! O iced aguenta uma chamada cheia de vídeo? Mede, com imagem gerada, uma tela 1080p a 60
//! quadros e 5 câmeras 720p a 30, em NV12 vindo da memória comum, que é o pior caso.
//!
//! `prova-iced cheio 12` ou `prova-iced vazio 12`: abre a janela por 12 segundos e diz
//! quantos quadros desenhou. Não captura nada, não toca som e não usa a rede.

use std::{
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Arc,
    },
    time::{Duration, Instant},
};

use iced::{
    mouse,
    wgpu::{self, util::DeviceExt},
    widget::{button, column, container, row, scrollable, shader, text},
    window, Element, Fill, Rectangle, Subscription, Task,
};

static DRAWN: AtomicU64 = AtomicU64::new(0);
static UPLOADED: AtomicU64 = AtomicU64::new(0);

fn main() -> iced::Result {
    let mut args = std::env::args().skip(1);
    let full = args.next().as_deref() != Some("vazio");
    let secs = args.next().and_then(|a| a.parse().ok()).unwrap_or(12);
    iced::application(move || App::new(full, secs), App::update, App::view)
        .title("Jambo Talk: prova de desenho (fecha sozinha)")
        .subscription(App::subscription)
        .window(window::Settings {
            size: iced::Size::new(1280.0, 800.0),
            level: window::Level::AlwaysOnBottom,
            ..Default::default()
        })
        .run()
}

/// Uma fonte de vídeo já descomprimida: poucos quadros prontos, repetidos em volta, pra
/// medir o desenho e não o gerador.
#[derive(Debug, Clone)]
struct Feed {
    id: usize,
    width: u32,
    height: u32,
    fps: u32,
    frames: Arc<Vec<Vec<u8>>>,
}

impl Feed {
    fn new(id: usize, width: u32, height: u32, fps: u32) -> Self {
        let frame = |n: u32| {
            let mut nv12 = vec![128_u8; (width * height * 3 / 2) as usize];
            for y in 0..height {
                for x in 0..width {
                    nv12[(y * width + x) as usize] =
                        (((x + n * 24 + id as u32 * 90) / 8) % 220 + 16) as u8;
                }
            }
            nv12
        };
        let frames = Arc::new((0..6).map(frame).collect());
        Self { id, width, height, fps, frames }
    }
}

struct App {
    feeds: Vec<Feed>,
    start: Instant,
    secs: u64,
    now: Duration,
}

#[derive(Debug, Clone)]
enum Message {
    Tick,
    Nothing,
}

impl App {
    fn new(full: bool, secs: u64) -> Self {
        let mut feeds = Vec::new();
        if full {
            feeds.push(Feed::new(0, 1920, 1080, 60));
            feeds.extend((1..=5).map(|id| Feed::new(id, 1280, 720, 30)));
        }
        Self { feeds, start: Instant::now(), secs, now: Duration::ZERO }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        if let Message::Tick = message {
            self.now = self.start.elapsed();
            if self.now.as_secs() >= self.secs {
                let secs = self.now.as_secs_f64();
                println!(
                    "vídeos desenhados por segundo: {:.0}; quadros novos enviados à placa por segundo: {:.0}",
                    DRAWN.load(Relaxed) as f64 / secs,
                    UPLOADED.load(Relaxed) as f64 / secs
                );
                return iced::exit();
            }
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Message> {
        let every = if self.feeds.is_empty() { 1000 } else { 16 };
        iced::time::every(Duration::from_millis(every)).map(|_| Message::Tick)
    }

    fn view(&self) -> Element<'_, Message> {
        let video = |feed: &Feed| {
            let index = (self.now.as_secs_f64() * f64::from(feed.fps)) as u64;
            shader(Video { feed: feed.clone(), index }).width(Fill).height(Fill)
        };
        let people = column((0..30).map(|n| text(format!("Pessoa de teste {n}")).into())).spacing(6);
        let side = container(scrollable(people)).width(200).padding(12);
        let mut stage = column![].spacing(8).width(Fill);
        if let Some((screen, cameras)) = self.feeds.split_first() {
            stage = stage.push(container(video(screen)).height(iced::FillPortion(3)));
            stage = stage.push(
                row(cameras.iter().map(|c| video(c).into()))
                    .spacing(8)
                    .height(iced::FillPortion(1)),
            );
        } else {
            stage = stage.push(container(text("Sem vídeo")).center(Fill));
        }
        let bar = row!["Microfone", "Câmera", "Tela", "Sair"]
            .spacing(8)
            .push(button("Botão").on_press(Message::Nothing));
        row![side, column![stage, bar].spacing(8).padding(8)].into()
    }
}

/// Um vídeo na tela: qual fonte e qual quadro dela.
#[derive(Debug, Clone)]
struct Video {
    feed: Feed,
    index: u64,
}

impl shader::Program<Message> for Video {
    type State = ();
    type Primitive = Video;

    fn draw(&self, _: &(), _: mouse::Cursor, _: Rectangle) -> Video {
        self.clone()
    }
}

struct Surface {
    size: (u32, u32),
    shown: Option<u64>,
    y: wgpu::Texture,
    uv: wgpu::Texture,
    bind: wgpu::BindGroup,
}

struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    surfaces: Vec<Option<Surface>>,
}

const WGSL: &str = r"
@group(0) @binding(0) var luma: texture_2d<f32>;
@group(0) @binding(1) var chroma: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
struct Out { @builtin(position) pos: vec4f, @location(0) uv: vec2f };
@vertex fn vs(@builtin(vertex_index) i: u32) -> Out {
  let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  return Out(vec4f(p * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), p);
}
@fragment fn fs(o: Out) -> @location(0) vec4f {
  let y = 1.1643 * (textureSample(luma, smp, o.uv).r - 0.0625);
  let c = textureSample(chroma, smp, o.uv).rg - 0.5;
  return vec4f(y + 1.7927 * c.g, y - 0.2132 * c.r - 0.5329 * c.g, y + 2.1124 * c.r, 1.0);
}";

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                texture(0),
                texture(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { pipeline, layout, sampler, surfaces: Vec::new() }
    }
}

impl Pipeline {
    fn surface(&self, device: &wgpu::Device, queue: &wgpu::Queue, size: (u32, u32)) -> Surface {
        let texture = |width: u32, height: u32, format, channels: u32| {
            device.create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                },
                Default::default(),
                &vec![128; (width * height * channels) as usize],
            )
        };
        let y = texture(size.0, size.1, wgpu::TextureFormat::R8Unorm, 1);
        let uv = texture(size.0 / 2, size.1 / 2, wgpu::TextureFormat::Rg8Unorm, 2);
        let (y_view, uv_view) =
            (y.create_view(&Default::default()), uv.create_view(&Default::default()));
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&y_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&uv_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        Surface { size, shown: None, y, uv, bind }
    }
}

impl shader::Primitive for Video {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &Rectangle,
        _: &shader::Viewport,
    ) {
        let (id, size) = (self.feed.id, (self.feed.width, self.feed.height));
        if pipeline.surfaces.len() <= id {
            pipeline.surfaces.resize_with(id + 1, || None);
        }
        if pipeline.surfaces[id].as_ref().is_none_or(|s| s.size != size) {
            pipeline.surfaces[id] = Some(pipeline.surface(device, queue, size));
        }
        let Some(surface) = &mut pipeline.surfaces[id] else { return };
        if surface.shown == Some(self.index) {
            return;
        }
        surface.shown = Some(self.index);
        let frame = &self.feed.frames[self.index as usize % self.feed.frames.len()];
        let (luma, chroma) = frame.split_at((size.0 * size.1) as usize);
        for (texture, data, width, height, stride) in [
            (&surface.y, luma, size.0, size.1, size.0),
            (&surface.uv, chroma, size.0 / 2, size.1 / 2, size.0),
        ] {
            queue.write_texture(
                texture.as_image_copy(),
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            );
        }
        UPLOADED.fetch_add(1, Relaxed);
    }

    fn draw(&self, pipeline: &Pipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let Some(Some(surface)) = pipeline.surfaces.get(self.feed.id) else { return true };
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &surface.bind, &[]);
        pass.draw(0..3, 0..1);
        DRAWN.fetch_add(1, Relaxed);
        true
    }
}
