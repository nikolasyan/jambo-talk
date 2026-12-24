//! O que vai direto pra placa de vídeo: desenhos e fotos (`sprites`), os quadros de vídeo
//! (`video`) e o fundo que se mexe (`noise`).
//!
//! O programa fecha na hora em qualquer pânico, e o `wgpu` entra em pânico com um erro que
//! ninguém trata. Por isso o primeiro desenho já liga quem escuta os erros da placa.
//!
//! Com a placa perdida não há conserto daqui: o `iced` guarda uma só, e mostrar o quadro
//! seguinte com ela é pânico. Quem sabe reabrir o app é o programa final ([`on_lost`]).

pub mod noise;
pub mod sprites;
pub mod video;

use std::sync::{Arc, Mutex, PoisonError};

use iced::{
    futures::channel::mpsc,
    wgpu::{self, util::DeviceExt},
};

/// O que faz a tela mexer sem ninguém ter clicado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wake {
    /// Chegou um quadro de vídeo: redesenha, sem refazer a tela.
    Frame,
    /// A placa de vídeo recusou alguma coisa.
    Trouble,
    /// Uma imagem maior do que a placa aceita.
    TooBig,
}

/// A placa é uma só, e quem avisa que ela falhou não sabe de qual janela está falando.
static LISTENER: Mutex<Option<mpsc::Sender<Wake>>> = Mutex::new(None);

pub(crate) fn listen(to: mpsc::Sender<Wake>) {
    *LISTENER.lock().unwrap_or_else(PoisonError::into_inner) = Some(to);
}

fn trouble() {
    let mut listener = LISTENER.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(listener) = listener.as_mut() {
        // Cheio: já há um aviso esperando.
        let _ = listener.try_send(Wake::Trouble);
    }
}

type OnLost = Box<dyn FnOnce() + Send>;

/// Se a placa já se perdeu, e quem quer saber disso.
struct Loss {
    lost: bool,
    tell: Option<OnLost>,
}

static LOSS: Mutex<Loss> = Mutex::new(Loss {
    lost: false,
    tell: None,
});

fn loss() -> std::sync::MutexGuard<'static, Loss> {
    LOSS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Chama `tell`, uma vez só, quando a placa de vídeo se perde: o driver travou, foi
/// atualizado ou a placa saiu. Se ela já se perdeu, chama na hora.
///
/// Quem chama é a linha que está desenhando, **antes** de mostrar o quadro. Mostrar é o que
/// derruba o programa: reabra o app aqui dentro e saia, sem voltar. Voltando, o pânico vem.
pub fn on_lost(tell: impl FnOnce() + Send + 'static) {
    let mut loss = loss();
    if loss.lost {
        drop(loss);
        tell();
    } else {
        loss.tell = Some(Box::new(tell));
    }
}

/// Se a placa de vídeo já se perdeu. Serve pra quem trata o pânico saber o motivo dele.
pub fn is_lost() -> bool {
    loss().lost
}

fn lost() {
    let tell = {
        let mut loss = loss();
        loss.lost = true;
        loss.tell.take()
    };
    if let Some(tell) = tell {
        tell();
    }
}

/// Troca o pânico do `wgpu` por um aviso. Pode ser chamado mais de uma vez.
fn watch(device: &wgpu::Device) {
    device.on_uncaptured_error(Arc::new(|error: wgpu::Error| {
        tracing::error!("placa de vídeo: {error}");
        trouble();
    }));
    device.set_device_lost_callback(|reason, message| {
        // Fechar a janela não passa por aqui: só perder.
        tracing::error!("placa de vídeo perdida ({reason:?}): {message}");
        lost();
    });
}

/// Um programa da placa que desenha um retângulo por vez.
fn quad_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    source: &str,
    textures: u32,
    buffers: &[wgpu::VertexBufferLayout<'_>],
    blend: wgpu::BlendState,
) -> (wgpu::RenderPipeline, wgpu::BindGroupLayout) {
    // Num alvo sRGB a placa converte sozinha, e as cores daqui já vêm prontas pra tela.
    let output = if format.is_srgb() {
        "fn output(c: vec4f) -> vec4f {
           let a = max(c.a, 0.0001);
           let s = clamp(c.rgb / a, vec3f(0.0), vec3f(1.0));
           let low = s / 12.92;
           let high = pow((s + 0.055) / 1.055, vec3f(2.4));
           return vec4f(select(high, low, s <= vec3f(0.04045)) * a, c.a);
         }"
    } else {
        "fn output(c: vec4f) -> vec4f { return c; }"
    };
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("jambo"),
        source: wgpu::ShaderSource::Wgsl(format!("{output}\n{source}").into()),
    });
    let entries: Vec<_> = (0..textures)
        .map(|binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        })
        .chain([wgpu::BindGroupLayoutEntry {
            binding: textures,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        }])
        .collect();
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("jambo"),
        entries: &entries,
    });
    let with_textures = [&layout];
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("jambo"),
        bind_group_layouts: if textures > 0 { &with_textures } else { &[] },
        push_constant_ranges: &[],
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("jambo"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });
    (pipeline, layout)
}

fn sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..wgpu::SamplerDescriptor::default()
    })
}

fn bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    textures: &[&wgpu::Texture],
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let views: Vec<_> = textures
        .iter()
        .map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()))
        .collect();
    let entries: Vec<_> = views
        .iter()
        .map(wgpu::BindingResource::TextureView)
        .chain([wgpu::BindingResource::Sampler(sampler)])
        .zip(0..)
        .map(|(resource, binding)| wgpu::BindGroupEntry { binding, resource })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("jambo"),
        layout,
        entries: &entries,
    })
}

/// `None` se a placa não aceita uma imagem desse tamanho.
fn texture(
    device: &wgpu::Device,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> Option<wgpu::Texture> {
    let max = device.limits().max_texture_dimension_2d;
    let fits = (1..=max).contains(&width) && (1..=max).contains(&height);
    fits.then(|| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("jambo"),
            size: extent(width, height),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
    })
}

fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

/// Os números de cada desenho, um atrás do outro. A posição de cada um fica no próprio
/// desenho, entre o `prepare` e o `draw`.
///
/// Só vai pra placa o que mudou. Cada gravação cria um pedaço de memória nela, e o driver da
/// Intel (30.0.101.2079, no DirectX 12) perde uns 100 bytes por pedaço criado, pra sempre: medido em
/// 24/12/2026. Uma chamada redesenha 10 vezes por segundo, e gravar tudo a cada vez somava uns 4 MB
/// por minuto.
struct Slots<const N: usize> {
    buffers: Vec<wgpu::Buffer>,
    /// O que cada posição tem na placa.
    written: Vec<[f32; N]>,
    used: u32,
    #[cfg(test)]
    writes: u32,
}

impl<const N: usize> Default for Slots<N> {
    fn default() -> Self {
        Self {
            buffers: Vec::new(),
            written: Vec::new(),
            used: 0,
            #[cfg(test)]
            writes: 0,
        }
    }
}

const PER_BUFFER: u32 = 64;

impl<const N: usize> Slots<N> {
    const SIZE: u64 = (N * 4) as u64;

    fn layout(attributes: &[wgpu::VertexAttribute]) -> wgpu::VertexBufferLayout<'_> {
        wgpu::VertexBufferLayout {
            array_stride: Self::SIZE,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes,
        }
    }

    fn push(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, values: [f32; N]) -> u32 {
        let slot = self.used;
        self.used += 1;
        match self.written.get_mut(slot as usize) {
            Some(before) if *before == values => return slot,
            Some(before) => *before = values,
            // As posições são usadas em ordem: esta é a próxima.
            None => self.written.push(values),
        }
        let (buffer, at) = ((slot / PER_BUFFER) as usize, slot % PER_BUFFER);
        while self.buffers.len() <= buffer {
            let empty = vec![0; (Self::SIZE * u64::from(PER_BUFFER)) as usize];
            self.buffers.push(
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("jambo"),
                    contents: &empty,
                    usage: wgpu::BufferUsages::VERTEX
                        | wgpu::BufferUsages::COPY_DST
                        | wgpu::BufferUsages::COPY_SRC,
                }),
            );
        }
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_ne_bytes()).collect();
        queue.write_buffer(&self.buffers[buffer], u64::from(at) * Self::SIZE, &bytes);
        #[cfg(test)]
        {
            self.writes += 1;
        }
        slot
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, slot: u32) {
        if let Some(buffer) = self.buffers.get((slot / PER_BUFFER) as usize) {
            let at = slot % PER_BUFFER;
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..4, at..at + 1);
        }
    }

    fn reset(&mut self) {
        self.used = 0;
    }
}

#[cfg(test)]
mod tests {
    use iced::futures::executor::block_on;

    use super::*;

    /// Sem janela. `None` se este PC não tem placa que sirva.
    fn card() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::default();
        let adapter = block_on(instance.request_adapter(&Default::default())).ok()?;
        block_on(adapter.request_device(&Default::default())).ok()
    }

    /// O que está gravado na placa, na ordem dos desenhos.
    fn written(device: &wgpu::Device, queue: &wgpu::Queue, slots: &Slots<8>) -> Vec<f32> {
        let size = Slots::<8>::SIZE * u64::from(PER_BUFFER);
        let mut all = Vec::new();
        for buffer in &slots.buffers {
            let copy = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut work = device.create_command_encoder(&Default::default());
            work.copy_buffer_to_buffer(buffer, 0, &copy, 0, size);
            queue.submit([work.finish()]);
            copy.slice(..)
                .map_async(wgpu::MapMode::Read, |done| done.unwrap());
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            let bytes = copy.slice(..).get_mapped_range();
            all.extend(
                bytes
                    .chunks(4)
                    .map(|b| f32::from_ne_bytes(b.try_into().unwrap())),
            );
        }
        all
    }

    /// Só gravar o que mudou não pode deixar nada velho nem no lugar de outro, também depois do
    /// primeiro pedaço.
    #[test]
    fn cada_desenho_fica_no_seu_lugar_na_placa() {
        let Some((device, queue)) = card() else {
            return;
        };
        let mut slots = Slots::<8>::default();
        let mut drawing: Vec<f32> = (0..PER_BUFFER * 2 + 9).map(|i| i as f32).collect();
        for step in 0..6 {
            match step {
                1 => drawing[PER_BUFFER as usize + 3] = 0.5,
                2 => drop(drawing.remove(2)),
                3 => drawing.reverse(),
                4 => drawing.truncate(PER_BUFFER as usize + 1),
                5 => drawing.extend((0..40).map(|i| i as f32 - 90.0)),
                _ => {}
            }
            slots.reset();
            for value in &drawing {
                slots.push(&device, &queue, [*value; 8]);
            }
            let want: Vec<f32> = drawing.iter().flat_map(|v| [*v; 8]).collect();
            let got = written(&device, &queue, &slots);
            assert!(got[..want.len()] == want, "passo {step}");
        }
    }

    /// Cada gravação cria memória na placa, e o driver da Intel não devolve tudo: redesenhar a
    /// mesma tela 10 vezes por segundo fazia o app crescer sem parar.
    #[test]
    fn redesenhar_igual_nao_grava_nada_na_placa() {
        let Some((device, queue)) = card() else {
            return;
        };
        let mut slots = Slots::<8>::default();
        // Mais que um pedaço, pra passar de um buffer pro outro.
        let mut drawing: Vec<[f32; 8]> = (0..PER_BUFFER + 6).map(|i| [i as f32; 8]).collect();
        let mut redraw = |drawing: &[[f32; 8]]| {
            let before = slots.writes;
            slots.reset();
            for (at, values) in (0..).zip(drawing) {
                assert_eq!(slots.push(&device, &queue, *values), at);
            }
            slots.writes - before
        };

        assert_eq!(
            redraw(&drawing),
            PER_BUFFER + 6,
            "o primeiro desenho grava tudo"
        );
        for _ in 0..100 {
            assert_eq!(redraw(&drawing), 0, "nada mudou");
        }

        drawing[3][5] = 0.5;
        assert_eq!(redraw(&drawing), 1, "só um mudou");

        // Um desenho saiu do começo: os outros andaram uma posição, e todos têm que ir.
        let first = drawing.remove(0);
        assert_eq!(redraw(&drawing), PER_BUFFER + 5);
        // A última posição ficou sem uso e ainda tem o que tinha.
        drawing.insert(0, first);
        assert_eq!(redraw(&drawing), PER_BUFFER + 5);
    }
}
