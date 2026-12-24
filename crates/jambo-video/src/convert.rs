//! Muda o tamanho e a cor da imagem, na placa de vídeo quando dá. Se não, no processador.

use std::{
    mem::ManuallyDrop,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, PoisonError,
    },
};

use windows::Win32::{
    Foundation::RECT,
    Graphics::{
        Direct3D11::{
            ID3D11VideoContext1, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
            D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_VIDEO_COLOR, D3D11_VIDEO_COLOR_0,
            D3D11_VIDEO_COLOR_RGBA, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
            D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
            D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
            D3D11_VIDEO_USAGE_OPTIMAL_SPEED, D3D11_VPIV_DIMENSION_TEXTURE2D,
            D3D11_VPOV_DIMENSION_TEXTURE2D,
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
    machine: Option<Arc<Machine>>,
    pool: Option<Pool>,
}

/// O conversor da placa. Todos os `Converter` de uma placa dividem o mesmo, e ele se solta com
/// o último: cada um montado custa uns 40 MB no driver da Intel, até pra uma imagem pequena
/// (medido em 24/12/2026). As medidas e as cores são ditas de novo a cada uso.
pub(crate) struct Machine {
    /// Os maiores tamanhos pra que ele foi montado.
    from: Size,
    to: Size,
    layout: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    /// Dizer as medidas e converter é uma coisa só: outra thread não pode entrar no meio.
    turn: Mutex<()>,
    /// Falhou uma vez: quem ainda o tem na mão troca por outro no próximo quadro.
    broken: AtomicBool,
}

impl Converter {
    /// Com `None`, ou numa placa que não converte, faz no processador.
    pub fn new(gpu: Option<&Gpu>) -> Self {
        Self {
            gpu: gpu.filter(|gpu| gpu.video().is_some()).cloned(),
            machine: None,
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
            self.on_gpu(&gpu, &from, size, format).map_err(|e| {
                if let Some(machine) = self.machine.take() {
                    machine.broken.store(true, Ordering::Relaxed);
                }
                gpu.explain(e)
            })?
        };
        Ok(Frame {
            image: Image::Texture(texture),
            time_us: frame.time_us,
        })
    }

    fn on_gpu(&mut self, gpu: &Gpu, from: &Texture, size: Size, format: Format) -> Result<Texture> {
        let what = "converter a imagem na placa";
        let (device, context) = gpu.video().ok_or(VideoError::Unsupported(what))?;
        let machine = Machine::of(gpu, self.machine.take(), from.size(), size)?;
        self.machine = Some(machine.clone());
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
                .CreateVideoProcessorInputView(
                    from.raw(),
                    &machine.layout,
                    &source,
                    Some(&mut input),
                )
                .doing(what)?;
            device
                .CreateVideoProcessorOutputView(
                    out.raw(),
                    &machine.layout,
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
            let turn = machine.turn.lock().unwrap_or_else(PoisonError::into_inner);
            machine.aim(context, (from.size(), from.format()), (size, format));
            let done = context.VideoProcessorBlt(
                &machine.processor,
                &output,
                0,
                std::slice::from_ref(&stream),
            );
            drop(turn);
            // O campo não se solta sozinho.
            ManuallyDrop::drop(&mut stream.pInputSurface);
            done.doing(what)?;
        }
        Ok(out)
    }
}

impl Machine {
    /// O que já existe nesta placa, ou um novo se estas medidas não cabem nele. `mine` é o que
    /// quem pede usou no quadro anterior: vale se o da placa já se soltou, como o de uma
    /// miniatura que durou um instante.
    fn of(gpu: &Gpu, mine: Option<Arc<Self>>, from: Size, to: Size) -> Result<Arc<Self>> {
        let mut now = gpu.machine().lock().unwrap_or_else(PoisonError::into_inner);
        let works = |one: &Arc<Self>| !one.broken.load(Ordering::Relaxed);
        let old = now.upgrade().filter(works).or(mine.filter(works));
        if let Some(old) = &old {
            if old.from.covers(from) && old.to.covers(to) {
                *now = Arc::downgrade(old);
                return Ok(old.clone());
            }
        }
        // A saída quase nunca passa do tamanho da fonte. Já montado pra ela, não precisa de outro
        // quando a versão maior ligar.
        let room = to.join(from);
        let (all_from, all_to) =
            old.map_or((from, room), |old| (old.from.join(from), old.to.join(room)));
        // Juntas, as medidas podem passar do limite da placa: aí vale só o que se pediu.
        let new = Self::new(gpu, all_from, all_to).or_else(|_| Self::new(gpu, from, to))?;
        let new = Arc::new(new);
        *now = Arc::downgrade(&new);
        Ok(new)
    }

    fn new(gpu: &Gpu, from: Size, to: Size) -> Result<Self> {
        let what = "preparar a conversão na placa";
        let (device, _) = gpu.video().ok_or(VideoError::Unsupported(what))?;
        let rate = DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        };
        let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.width,
            InputHeight: from.height,
            OutputFrameRate: rate,
            OutputWidth: to.width,
            OutputHeight: to.height,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        // SAFETY: os ponteiros são de variáveis daqui.
        unsafe {
            let layout = device.CreateVideoProcessorEnumerator(&desc).doing(what)?;
            let processor = device.CreateVideoProcessor(&layout, 0).doing(what)?;
            Ok(Self {
                from,
                to,
                layout,
                processor,
                turn: Mutex::default(),
                broken: AtomicBool::new(false),
            })
        }
    }

    /// Diz as medidas e as cores do próximo uso. Só com a vez na mão.
    fn aim(&self, context: &ID3D11VideoContext1, from: (Size, Format), to: (Size, Format)) {
        let processor = &self.processor;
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
        // SAFETY: os ponteiros são de variáveis daqui.
        unsafe {
            // Sem dizer a cor, cada placa escolhe a sua conforme o tamanho.
            context.VideoProcessorSetStreamColorSpace1(processor, 0, colour(from.1));
            context.VideoProcessorSetOutputColorSpace1(processor, colour(to.1));
            // Nada de "melhorar" a imagem por conta própria.
            context.VideoProcessorSetStreamAutoProcessingMode(processor, 0, false);
            context.VideoProcessorSetStreamFrameFormat(
                processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            context.VideoProcessorSetStreamSourceRect(processor, 0, true, Some(&source));
            context.VideoProcessorSetStreamDestRect(processor, 0, true, Some(&target));
            context.VideoProcessorSetOutputBackgroundColor(processor, false, &black);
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
    use std::ptr;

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

    /// O app converte a mesma imagem pra se ver e pra cada versão que manda. Um conversor da
    /// placa pra cada uma custava 40 MB por cabeça.
    #[test]
    fn todos_dividem_o_mesmo_conversor_da_placa() {
        let gpu = Gpu::open().unwrap();
        // Numa máquina sem placa que converta, não há o que dividir.
        if gpu.video().is_none() {
            return;
        }
        let frame = Frame::in_memory(bars(Size::new(640, 360), 1), 0);
        let sizes = [(320, 180), (640, 360), (160, 96)].map(|(w, h)| Size::new(w, h));
        let mut all = sizes.map(|size| {
            let mut one = Converter::new(Some(&gpu));
            one.convert(&frame, size, Format::Nv12).unwrap();
            one
        });
        let of = |one: &Converter| one.machine.as_ref().map(Arc::as_ptr).unwrap();
        assert!(all.iter().all(|one| ptr::eq(of(one), of(&all[0]))));
        // Uma imagem maior monta outro, e todos passam pra ele.
        let big = Frame::in_memory(bars(Size::new(800, 600), 1), 0);
        for (one, size) in all.iter_mut().zip(sizes) {
            one.convert(&big, size, Format::Nv12).unwrap();
        }
        assert!(all.iter().all(|one| ptr::eq(of(one), of(&all[0]))));
        // Sem ninguém usando, ele se solta.
        drop(all);
        assert!(gpu.machine().lock().unwrap().upgrade().is_none());
    }

    /// A lista de telas tira miniaturas com a câmera no ar: a dela não pode jogar fora o conversor
    /// de quem segue usando.
    #[test]
    fn quem_passa_um_instante_nao_troca_o_conversor_dos_outros() {
        let gpu = Gpu::open().unwrap();
        if gpu.video().is_none() {
            return;
        }
        let small = Frame::in_memory(bars(Size::new(640, 360), 1), 0);
        let tall = Frame::in_memory(bars(Size::new(400, 900), 1), 0);
        let to = Size::new(320, 180);
        let mut camera = Converter::new(Some(&gpu));
        camera.convert(&small, to, Format::Nv12).unwrap();
        let of = |one: &Converter| one.machine.as_ref().map(Arc::as_ptr).unwrap();
        let before = of(&camera);
        let mut thumbnail = Converter::new(Some(&gpu));
        thumbnail.convert(&tall, to, Format::Bgra).unwrap();
        assert!(!ptr::eq(of(&thumbnail), before), "não cabia no da câmera");
        drop(thumbnail);
        camera.convert(&small, to, Format::Nv12).unwrap();
        assert!(ptr::eq(of(&camera), before));
        // E quem chega depois divide o da câmera de novo.
        let mut next = Converter::new(Some(&gpu));
        next.convert(&small, to, Format::Nv12).unwrap();
        assert!(ptr::eq(of(&next), before));
    }

    /// O montado pra um serve pros dois formatos: em pé e deitado se alternando não trocam.
    #[test]
    fn o_conversor_cresce_pra_caber_todos() {
        let gpu = Gpu::open().unwrap();
        if gpu.video().is_none() {
            return;
        }
        let wide = Frame::in_memory(bars(Size::new(900, 400), 1), 0);
        let tall = Frame::in_memory(bars(Size::new(400, 900), 1), 0);
        let to = Size::new(320, 180);
        let (mut a, mut b) = (Converter::new(Some(&gpu)), Converter::new(Some(&gpu)));
        let of = |one: &Converter| one.machine.as_ref().map(Arc::as_ptr).unwrap();
        a.convert(&wide, to, Format::Nv12).unwrap();
        b.convert(&tall, to, Format::Nv12).unwrap();
        a.convert(&wide, to, Format::Nv12).unwrap();
        let both = of(&b);
        assert!(ptr::eq(of(&a), both));
        for _ in 0..3 {
            a.convert(&wide, to, Format::Nv12).unwrap();
            b.convert(&tall, to, Format::Nv12).unwrap();
            assert!(ptr::eq(of(&a), both) && ptr::eq(of(&b), both));
        }
    }

    /// Um conversor quebrado não pode voltar pela mão de quem ainda o segura.
    #[test]
    fn conversor_que_falhou_e_trocado_por_todos() {
        let gpu = Gpu::open().unwrap();
        if gpu.video().is_none() {
            return;
        }
        let frame = Frame::in_memory(bars(Size::new(640, 360), 1), 0);
        let to = Size::new(320, 180);
        let mut all = [Converter::new(Some(&gpu)), Converter::new(Some(&gpu))];
        for one in &mut all {
            one.convert(&frame, to, Format::Nv12).unwrap();
        }
        let bad = all[0].machine.clone().unwrap();
        bad.broken.store(true, Ordering::Relaxed);
        for one in &mut all {
            one.convert(&frame, to, Format::Nv12).unwrap();
            assert!(!Arc::ptr_eq(one.machine.as_ref().unwrap(), &bad));
        }
        let of = |one: &Converter| one.machine.as_ref().map(Arc::as_ptr).unwrap();
        assert!(ptr::eq(of(&all[0]), of(&all[1])));
    }

    /// Numa janela que encolheu, a textura segue do tamanho antigo e o resto dela é lixo.
    #[test]
    fn o_que_sobra_na_textura_nao_aparece() {
        let gpu = Gpu::open().unwrap();
        if gpu.video().is_none() {
            return;
        }
        let (whole, seen) = (Size::new(640, 480), Size::new(320, 240));
        let mut data = Vec::new();
        for y in 0..whole.height {
            for x in 0..whole.width {
                let inside = x < seen.width && y < seen.height;
                data.extend(if inside {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                });
            }
        }
        let pixels = Pixels::new(whole, Format::Bgra, data).unwrap();
        let full = Texture::upload(&gpu, &pixels).unwrap();
        let part = Texture::wrap(&gpu, full.raw().clone(), seen, Format::Bgra, None);
        let frame = Frame {
            image: Image::Texture(part),
            time_us: 0,
        };
        let out = Converter::new(Some(&gpu))
            .convert(&frame, Size::new(160, 120), Format::Bgra)
            .unwrap();
        let out = out.to_memory().unwrap();
        let red = out.data().chunks(4).filter(|p| p[2] > 40).count();
        assert_eq!(red, 0, "pontos com o que estava fora da janela");
    }

    /// Sem dizer a cor, a placa escolhe outra conta, e a imagem chega com o tom errado.
    #[test]
    fn a_cor_da_placa_e_a_da_nossa_conta() {
        let gpu = Gpu::open().unwrap();
        let (size, to) = (Size::new(640, 360), Size::new(320, 180));
        let (mut on_gpu, mut on_cpu) = (Converter::new(Some(&gpu)), Converter::new(None));
        for bgr in [[0, 0, 255], [0, 255, 0], [255, 0, 0], [90, 120, 30]] {
            let data = [bgr[0], bgr[1], bgr[2], 255].repeat(640 * 360);
            let flat = Pixels::new(size, Format::Bgra, data).unwrap();
            let nv12 = flat.convert(size, Format::Nv12);
            for (from, format) in [(flat, Format::Nv12), (nv12, Format::Bgra)] {
                let frame = Frame::in_memory(from, 0);
                let of = |one: &mut Converter| {
                    let out = one.convert(&frame, to, format).unwrap();
                    out.to_memory().unwrap().data().to_vec()
                };
                let (a, b) = (of(&mut on_gpu), of(&mut on_cpu));
                let worst = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(worst <= Some(4), "{bgr:?} pra {format:?}: {worst:?}");
            }
        }
    }

    /// Dividir não pode misturar: cada thread pede um tamanho e uma cor, ao mesmo tempo.
    #[test]
    fn varias_threads_ao_mesmo_tempo_nao_trocam_as_medidas() {
        let gpu = Gpu::open().unwrap();
        let frame = Frame::in_memory(bars(Size::new(1280, 720), 3), 0);
        let jobs = [
            (Size::new(640, 360), Format::Nv12),
            (Size::new(1280, 720), Format::Nv12),
            (Size::new(300, 400), Format::Bgra),
        ];
        std::thread::scope(|scope| {
            for (size, format) in jobs {
                let (gpu, frame) = (&gpu, &frame);
                scope.spawn(move || {
                    let mut mine = Converter::new(Some(gpu));
                    let mut picture = || {
                        let out = mine.convert(frame, size, format).unwrap();
                        out.to_memory().unwrap().data().to_vec()
                    };
                    let first = picture();
                    let want = frame.to_memory().unwrap().convert(size, format);
                    let got = Pixels::new(size, format, first.clone()).unwrap();
                    assert!(likeness(&got, &want).unwrap() > 20.0);
                    for _ in 0..100 {
                        assert!(picture() == first, "{size:?} {format:?} mudou");
                    }
                });
            }
        });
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
