//! Muda o tamanho e a cor da imagem, na placa de vídeo quando dá. Se não, no processador.

use std::mem::ManuallyDrop;

use windows::Win32::{
    Foundation::RECT,
    Graphics::{
        Direct3D11::{
            ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator, D3D11_TEX2D_VPIV,
            D3D11_TEX2D_VPOV, D3D11_VIDEO_COLOR, D3D11_VIDEO_COLOR_0, D3D11_VIDEO_COLOR_RGBA,
            D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
            D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0,
            D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0,
            D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
            D3D11_VPIV_DIMENSION_TEXTURE2D, D3D11_VPOV_DIMENSION_TEXTURE2D,
        },
        Dxgi::Common::{
            DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_TYPE,
            DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, DXGI_RATIONAL,
        },
    },
};

use crate::{
    error::{Doing, Result, VideoError},
    frame::{Frame, Image, Pool, Texture},
    gpu::Gpu,
    pixels::Format,
    size::Size,
};

/// Converte quadros pra um tamanho e um formato. Guarda o que dá pra reaproveitar entre um
/// quadro e outro, então vale ter um pra cada destino.
pub struct Converter {
    gpu: Option<Gpu>,
    ready: Option<Ready>,
    pool: Option<Pool>,
}

/// O conversor da placa, montado pra um par de tamanhos.
struct Ready {
    from: (Size, Format),
    to: (Size, Format),
    layout: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
}

impl Converter {
    /// Com `None`, ou numa placa que não converte, faz no processador.
    pub fn new(gpu: Option<&Gpu>) -> Self {
        Self {
            gpu: gpu.filter(|gpu| gpu.video().is_some()).cloned(),
            ready: None,
            pool: None,
        }
    }

    /// A imagem inteira dentro de `size`, na proporção certa, sem esticar e com borda preta no
    /// que sobrar. Se já está assim, devolve o mesmo quadro.
    pub fn convert(&mut self, frame: &Frame, size: Size, format: Format) -> Result<Frame> {
        if format == Format::Nv12
            && (!size.width.is_multiple_of(2) || !size.height.is_multiple_of(2))
        {
            return Err(VideoError::NoCodec("converter pra uma medida ímpar"));
        }
        let Some(gpu) = self.gpu.clone() else {
            let pixels = frame.to_memory()?;
            if pixels.size() == size && pixels.format() == format {
                return Ok(Frame {
                    image: Image::Memory(pixels),
                    time_us: frame.time_us,
                });
            }
            return Ok(Frame::in_memory(
                pixels.convert(size, format),
                frame.time_us,
            ));
        };
        gpu.check()?;
        let from = match &frame.image {
            Image::Texture(texture) if *texture.gpu() == gpu => texture.clone(),
            Image::Texture(_) => return Err(VideoError::OtherGpu),
            Image::Memory(pixels) => Texture::upload(&gpu, pixels)?,
        };
        let texture = if from.size() == size && from.format() == format {
            from
        } else {
            self.on_gpu(&gpu, &from, size, format)
                .map_err(|e| gpu.explain(e))?
        };
        Ok(Frame {
            image: Image::Texture(texture),
            time_us: frame.time_us,
        })
    }

    fn on_gpu(&mut self, gpu: &Gpu, from: &Texture, size: Size, format: Format) -> Result<Texture> {
        let what = "converter a imagem na placa";
        let (device, context) = gpu.video().ok_or(VideoError::Unsupported(what))?;
        let key = ((from.size(), from.format()), (size, format));
        let ready = match &mut self.ready {
            Some(ready) if (ready.from, ready.to) == key => ready,
            slot => slot.insert(Ready::new(gpu, key.0, key.1)?),
        };
        let pool = match &mut self.pool {
            Some(pool) if pool.fits(gpu, size, format) => pool,
            slot => slot.insert(Pool::new(gpu, size, format)),
        };
        let out = pool.take()?;
        let source = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV::default(),
            },
        };
        let target = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPOV::default(),
            },
        };
        let (mut input, mut output) = (None, None);
        // SAFETY: as texturas são desta placa e vivem até o fim da função, e as descrições
        // são variáveis daqui. A placa segura sozinha o que ainda estiver usando.
        unsafe {
            device
                .CreateVideoProcessorInputView(from.raw(), &ready.layout, &source, Some(&mut input))
                .doing(what)?;
            device
                .CreateVideoProcessorOutputView(
                    out.raw(),
                    &ready.layout,
                    &target,
                    Some(&mut output),
                )
                .doing(what)?;
            let output = output.ok_or(VideoError::Stuck(what))?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(input),
                ..Default::default()
            };
            let done = context.VideoProcessorBlt(
                &ready.processor,
                &output,
                0,
                std::slice::from_ref(&stream),
            );
            // O campo não se solta sozinho.
            ManuallyDrop::drop(&mut stream.pInputSurface);
            done.doing(what)?;
        }
        Ok(out)
    }
}

impl Ready {
    fn new(gpu: &Gpu, from: (Size, Format), to: (Size, Format)) -> Result<Self> {
        let what = "preparar a conversão na placa";
        let (device, context) = gpu.video().ok_or(VideoError::Unsupported(what))?;
        let rate = DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        };
        let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.0.width,
            InputHeight: from.0.height,
            OutputFrameRate: rate,
            OutputWidth: to.0.width,
            OutputHeight: to.0.height,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        let place = from.0.place_in(to.0);
        let source = rect(0, 0, from.0);
        let target = rect(place.x, place.y, place.size);
        let black = D3D11_VIDEO_COLOR {
            Anonymous: D3D11_VIDEO_COLOR_0 {
                RGBA: D3D11_VIDEO_COLOR_RGBA {
                    R: 0.0,
                    G: 0.0,
                    B: 0.0,
                    A: 1.0,
                },
            },
        };
        // SAFETY: os ponteiros são de variáveis daqui, e o conversor é só nosso.
        unsafe {
            let layout = device.CreateVideoProcessorEnumerator(&desc).doing(what)?;
            let processor = device.CreateVideoProcessor(&layout, 0).doing(what)?;
            // Sem dizer a cor, cada placa escolhe a sua conforme o tamanho.
            context.VideoProcessorSetStreamColorSpace1(&processor, 0, colour(from.1));
            context.VideoProcessorSetOutputColorSpace1(&processor, colour(to.1));
            // Nada de "melhorar" a imagem por conta própria.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            context.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            context.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&source));
            context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&target));
            context.VideoProcessorSetOutputBackgroundColor(&processor, false, &black);
            Ok(Self {
                from,
                to,
                layout,
                processor,
            })
        }
    }
}

fn rect(x: u32, y: u32, size: Size) -> RECT {
    RECT {
        left: x as i32,
        top: y as i32,
        right: (x + size.width) as i32,
        bottom: (y + size.height) as i32,
    }
}

fn colour(format: Format) -> DXGI_COLOR_SPACE_TYPE {
    match format {
        Format::Bgra => DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
        Format::Nv12 => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        pattern::bars,
        pixels::{likeness, Pixels},
    };

    /// A placa tem que dar a mesma imagem que a conta feita aqui, na cor e no lugar.
    #[test]
    fn a_placa_e_o_processador_dao_a_mesma_imagem() {
        let gpu = Gpu::open().unwrap();
        let mut on_gpu = Converter::new(Some(&gpu));
        let mut on_cpu = Converter::new(None);
        for (from, to) in [
            (Size::new(1280, 720), Size::new(1280, 720)),
            (Size::new(1920, 1080), Size::new(960, 540)),
            (Size::new(801, 601), Size::new(640, 480)),
            (Size::new(300, 200), Size::new(640, 360)),
            (Size::new(400, 900), Size::new(640, 360)),
        ] {
            let frame = Frame::in_memory(bars(from, 7), 5);
            for format in [Format::Nv12, Format::Bgra] {
                let a = on_gpu.convert(&frame, to, format).unwrap();
                let b = on_cpu.convert(&frame, to, format).unwrap();
                assert_eq!((a.size(), a.format(), a.time_us), (to, format, 5));
                let same = likeness(&a.to_memory().unwrap(), &b.to_memory().unwrap()).unwrap();
                println!(
                    "{from:?} → {to:?} {format:?} em {}: {same:.1} dB",
                    gpu.name()
                );
                // Quando a conta não é exata, cada placa suaviza de um jeito as linhas finas.
                let exact = from.width % to.width == 0;
                let least = if exact { 40.0 } else { 20.0 };
                assert!(same > least, "{from:?} → {to:?} {format:?}: {same:.1} dB");
            }
        }
    }

    #[test]
    fn ida_e_volta_de_cor_quase_nao_muda() {
        let gpu = Gpu::open().unwrap();
        let size = Size::new(640, 360);
        let flat = |bgr: [u8; 3]| {
            let data = [bgr[0], bgr[1], bgr[2], 255].repeat(640 * 360);
            Pixels::new(size, Format::Bgra, data).unwrap()
        };
        for gpu in [Some(&gpu), None] {
            let mut there = Converter::new(gpu);
            let mut back = Converter::new(gpu);
            for bgr in [
                [0, 0, 255],
                [0, 255, 0],
                [255, 0, 0],
                [255, 255, 255],
                [90, 120, 30],
            ] {
                let frame = Frame::in_memory(flat(bgr), 0);
                let nv12 = there.convert(&frame, size, Format::Nv12).unwrap();
                let again = back.convert(&nv12, size, Format::Bgra).unwrap();
                let pixels = again.to_memory().unwrap();
                let middle = &pixels.data()[(180 * 640 + 320) * 4..][..3];
                for (got, want) in middle.iter().zip(bgr) {
                    assert!(
                        got.abs_diff(want) <= 4,
                        "{bgr:?} virou {middle:?} em {gpu:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn as_texturas_sao_reaproveitadas_sem_estragar_a_que_esta_em_uso() {
        let gpu = Gpu::open().unwrap();
        let mut converter = Converter::new(Some(&gpu));
        let size = Size::new(320, 180);
        let shots: Vec<Pixels> = (0..30).map(|i| bars(size, i * 3)).collect();
        let mut held = Vec::new();
        for shot in &shots {
            let frame = Frame::in_memory(shot.clone(), 0);
            held.push(converter.convert(&frame, size, Format::Nv12).unwrap());
        }
        for (frame, shot) in held.iter().zip(&shots) {
            let want = shot.convert(size, Format::Nv12);
            assert!(likeness(&frame.to_memory().unwrap(), &want).unwrap() > 24.0);
        }
    }

    #[test]
    fn quadro_de_outra_placa_e_recusado_mas_vai_pela_memoria() {
        let (a, b) = (Gpu::open().unwrap(), Gpu::open().unwrap());
        let size = Size::new(320, 180);
        let frame = Frame::in_memory(bars(size, 1), 0);
        let on_a = Converter::new(Some(&a))
            .convert(&frame, size, Format::Nv12)
            .unwrap();
        // Numa máquina sem placa que converta, tudo já anda em memória comum.
        if on_a.gpu().is_none() {
            return;
        }
        let small = Size::new(160, 96);
        let mut other = Converter::new(Some(&b));
        let refused = other.convert(&on_a, small, Format::Nv12).unwrap_err();
        assert_eq!(refused, VideoError::OtherGpu);
        let moved = Frame {
            image: Image::Memory(on_a.to_memory().unwrap()),
            time_us: 0,
        };
        assert!(other.convert(&moved, small, Format::Nv12).is_ok());
    }

    #[test]
    fn placa_perdida_da_o_erro_certo_e_a_proxima_e_outra() {
        let graphics = crate::Graphics::new();
        let gpu = graphics.current().unwrap();
        assert_eq!(graphics.current().unwrap(), gpu);
        let mut converter = Converter::new(Some(&gpu));
        gpu.pretend_lost();
        let frame = Frame::in_memory(bars(Size::new(320, 180), 0), 0);
        if gpu.is_hardware() {
            let lost = converter.convert(&frame, Size::new(160, 96), Format::Nv12);
            assert_eq!(lost.unwrap_err(), VideoError::GpuLost);
        }
        let new = graphics.current().unwrap();
        assert_ne!(new.id(), gpu.id());
        assert!(new.check().is_ok());
    }
}
