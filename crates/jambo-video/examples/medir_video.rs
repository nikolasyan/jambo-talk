//! Mede, neste PC, quanto custa cada passo da imagem e quantos vídeos ao mesmo tempo ele
//! aguenta. Só imagem gerada: não olha a tela nem a câmera.
//!
//! `cargo run --offline --release -p jambo-video --example medir_video`

#[cfg(windows)]
fn main() {
    imp::main();
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod imp {
    use std::time::{Duration, Instant};

    use jambo_video::{
        pattern::storm, Converter, Decoder, Encoded, Encoder, EncoderSettings, Engine, Format,
        Frame, Gpu, Size,
    };
    use windows::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };

    const FHD: Size = Size::new(1920, 1080);
    const HD: Size = Size::new(1280, 720);
    /// Cada medida de vários ao mesmo tempo dura isto.
    const LONG: Duration = Duration::from_secs(3);

    pub fn main() {
        let gpu = Gpu::open().expect("sem placa");
        println!("placa: {} (de verdade: {})", gpu.name(), gpu.is_hardware());
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        println!("{cores} núcleos lógicos\n");
        // O teto combinado pra quem não tem compressão na placa. Só ele, com `-- 720`.
        if std::env::args().nth(1).as_deref() == Some("720") {
            println!("1280x720 a 30 ao mesmo tempo, só no processador");
            for _ in 0..5 {
                together(&gpu, HD, 2, 5, Engine::Processor);
            }
            return;
        }
        for (fps, bitrate) in [(30, 4_000_000), (60, 6_000_000)] {
            for engine in [Engine::Auto, Engine::Processor] {
                steps(&gpu, fps, bitrate, engine);
            }
        }
        for size in [Size::new(854, 480), HD, FHD] {
            download(&gpu, size);
        }
        for engine in [Engine::Auto, Engine::Processor] {
            println!("\n1080p30 ao mesmo tempo, {engine:?}");
            for (sends, receives) in [
                (1, 0),
                (2, 0),
                (4, 0),
                (6, 0),
                (8, 0),
                (0, 5),
                (0, 8),
                (0, 12),
                (2, 5),
                (2, 7),
            ] {
                if !together(&gpu, FHD, sends, receives, engine) && sends * receives > 0 {
                    break;
                }
            }
        }
    }

    /// Imagens BGRA já na placa, como as que a captura entrega.
    fn pictures(gpu: Option<&Gpu>, size: Size) -> Vec<Frame> {
        let mut up = Converter::new(gpu);
        (0..8)
            .map(|i| {
                let frame = Frame::in_memory(storm(size, i), 0);
                up.convert(&frame, size, Format::Bgra).expect("subir")
            })
            .collect()
    }

    fn open(gpu: &Gpu, size: Size, fps: u32, bitrate: u32, engine: Engine) -> (Converter, Encoder) {
        let settings = EncoderSettings { size, fps, bitrate };
        let encoder = Encoder::open(Some(gpu), settings, engine).expect("abrir compressor");
        (Converter::new(Some(gpu)), encoder)
    }

    fn steps(gpu: &Gpu, fps: u32, bitrate: u32, engine: Engine) {
        let pictures = pictures(Some(gpu), FHD);
        let began = Instant::now();
        let (mut converter, mut encoder) = open(gpu, FHD, fps, bitrate, engine);
        let opened = began.elapsed();
        let mut decoder = Decoder::open(Some(gpu), FHD, engine).expect("abrir");
        let (mut convert, mut encode, mut decode) = (Vec::new(), Vec::new(), Vec::new());
        let (cpu, wall) = (cpu_time(), Instant::now());
        for i in 0..120u64 {
            let mut frame = pictures[i as usize % pictures.len()].clone();
            frame.time_us = i * 1_000_000 / u64::from(fps);
            let t = Instant::now();
            let nv12 = converter.convert(&frame, FHD, Format::Nv12).expect("cor");
            convert.push(t.elapsed());
            let t = Instant::now();
            let packets = encoder.encode(&nv12, false).expect("comprimir");
            encode.push(t.elapsed());
            for packet in packets {
                let t = Instant::now();
                let images = decoder.decode(&packet.data, packet.time_us).expect("abrir");
                decode.push(t.elapsed());
                assert!(images.len() <= 1);
            }
        }
        let used = (cpu_time() - cpu).as_secs_f64() * 1_000.0 / 120.0;
        println!(
            "1080p{fps} {engine:?}: comprime em {} (placa: {}), abre pela placa: {}, abriu o compressor em {opened:.0?}",
            encoder.name(),
            encoder.on_card(),
            decoder.on_card(),
        );
        println!(
            "  cor {} | comprimir {} | descomprimir {} | {used:.1} ms de processador por quadro, {:.1} ms no relógio",
            show(convert),
            show(encode),
            show(decode),
            wall.elapsed().as_secs_f64() * 1_000.0 / 120.0,
        );
    }

    /// Trazer da placa pra memória comum, que é como o iced recebe.
    fn download(gpu: &Gpu, size: Size) {
        let pictures = pictures(Some(gpu), size);
        let mut converter = Converter::new(Some(gpu));
        let mut times = Vec::new();
        let mut spent = Duration::ZERO;
        for i in 0..200 {
            let picture = &pictures[i % pictures.len()];
            let nv12 = converter.convert(picture, size, Format::Nv12).expect("cor");
            // Deixa a conversão acabar, pra medir só a cópia.
            std::thread::sleep(Duration::from_millis(8));
            let (cpu, t) = (cpu_time(), Instant::now());
            let _ = nv12.to_memory().expect("trazer");
            times.push(t.elapsed());
            spent += cpu_time() - cpu;
        }
        println!(
            "trazer {}x{} da placa pra memória: {}, {:.2} ms de processador",
            size.width,
            size.height,
            show(times),
            spent.as_secs_f64() * 1_000.0 / 200.0,
        );
    }

    /// Todos no ritmo de 30 por segundo. Devolve se deu conta.
    fn together(gpu: &Gpu, size: Size, sends: usize, receives: usize, engine: Engine) -> bool {
        let bitrate = if size == HD { 1_500_000 } else { 4_000_000 };
        let pictures = pictures(Some(gpu), size);
        // Um vídeo pronto, pra quem só recebe.
        let (mut converter, mut encoder) = open(gpu, size, 30, bitrate, engine);
        let film: Vec<Encoded> = (0..60u64)
            .flat_map(|i| {
                let mut frame = pictures[i as usize % pictures.len()].clone();
                frame.time_us = i * 33_333;
                let nv12 = converter.convert(&frame, size, Format::Nv12).expect("cor");
                encoder.encode(&nv12, false).expect("comprimir")
            })
            .collect();
        drop(encoder);
        // Abre todos antes de contar o tempo.
        let encoders: Vec<_> = (0..sends)
            .map(|_| open(gpu, size, 30, bitrate, engine))
            .collect();
        let on_card = encoders.iter().filter(|(_, e)| e.on_card()).count();
        let decoders: Vec<_> = (0..receives)
            .map(|_| Decoder::open(Some(gpu), size, engine).expect("abrir"))
            .collect();
        let (cpu, wall) = (cpu_time(), Instant::now());
        let done: Vec<(bool, Vec<Duration>)> = std::thread::scope(|scope| {
            let mut threads = Vec::new();
            for (mut converter, mut encoder) in encoders {
                let pictures = &pictures;
                threads.push(scope.spawn(move || {
                    paced(true, |i| {
                        let mut frame = pictures[i % pictures.len()].clone();
                        frame.time_us = i as u64 * 33_333;
                        let nv12 = converter.convert(&frame, size, Format::Nv12).expect("cor");
                        encoder.encode(&nv12, false).expect("comprimir");
                    })
                }));
            }
            for mut decoder in decoders {
                let film = &film;
                threads.push(scope.spawn(move || {
                    paced(false, |i| {
                        let packet = &film[i % film.len()];
                        for image in decoder.decode(&packet.data, i as u64).expect("abrir") {
                            let _ = image.to_memory().expect("trazer");
                        }
                    })
                }));
            }
            threads.into_iter().filter_map(|t| t.join().ok()).collect()
        });
        let share = (cpu_time() - cpu).as_secs_f64()
            / wall.elapsed().as_secs_f64()
            / std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let slowest =
            done.iter().map(|(_, t)| t.len()).min().unwrap_or(0) as f64 / LONG.as_secs_f64();
        let ok = slowest >= 28.5;
        println!(
            "  {sends} enviando ({on_card} na placa) + {receives} recebendo: {} pior {slowest:.1} por segundo, processador do PC {:.0}%",
            if ok { "ok," } else { "NÃO DÁ," },
            share * 100.0,
        );
        for (sending, name) in [
            (true, "cor + comprimir"),
            (false, "abrir + trazer pra memória"),
        ] {
            let mine = done.iter().filter(|(s, _)| *s == sending);
            let times: Vec<Duration> = mine.flat_map(|(_, t)| t.clone()).collect();
            if !times.is_empty() {
                println!("      {name}: {}", show(times));
            }
        }
        ok
    }

    /// Faz `work` 30 vezes por segundo, ou o quanto der. Devolve quanto cada vez demorou.
    fn paced(sending: bool, mut work: impl FnMut(usize)) -> (bool, Vec<Duration>) {
        let began = Instant::now();
        let mut times = Vec::new();
        while began.elapsed() < LONG {
            let t = Instant::now();
            work(times.len());
            times.push(t.elapsed());
            let next = Duration::from_micros(times.len() as u64 * 33_333);
            std::thread::sleep(next.saturating_sub(began.elapsed()));
        }
        (sending, times)
    }

    /// Mediana e o pior de cada 20.
    fn show(mut times: Vec<Duration>) -> String {
        times.sort();
        let ms = |t: Option<&Duration>| t.map_or(0.0, |t| t.as_secs_f64() * 1_000.0);
        format!(
            "{:.1} ms (95%: {:.1})",
            ms(times.get(times.len() / 2)),
            ms(times.get(times.len() * 95 / 100)),
        )
    }

    /// Quanto processador este programa já usou, somando todos os núcleos.
    fn cpu_time() -> Duration {
        let mut times = [FILETIME::default(); 4];
        let [made, ended, kernel, user] = &mut times;
        // SAFETY: os quatro são variáveis daqui.
        let _ = unsafe { GetProcessTimes(GetCurrentProcess(), made, ended, kernel, user) };
        let ticks = |t: &FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
        Duration::from_nanos((ticks(kernel) + ticks(user)) * 100)
    }
}
