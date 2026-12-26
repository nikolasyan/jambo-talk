//! Comprimir e descomprimir de verdade, com imagem gerada, na placa e no processador.
#![cfg(windows)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use jambo_video::{
    h264, likeness,
    pattern::{bars, storm},
    Converter, Decoder, Encoded, Encoder, EncoderSettings, Engine, Format, Frame, Gpu, Image,
    Pixels, Size,
};

const ENGINES: [Engine; 2] = [Engine::Auto, Engine::Processor];

/// As qualidades de hoje, da câmera e da tela (`src/lib/rtc/media.ts`).
const QUALITIES: [(u32, u32, u32, u32); 8] = [
    (1280, 720, 60, 2_500_000),
    (1280, 720, 30, 1_500_000),
    (640, 360, 30, 600_000),
    (320, 180, 15, 200_000),
    (1920, 1080, 60, 6_000_000),
    (1920, 1080, 30, 4_000_000),
    (1280, 720, 30, 2_000_000),
    (854, 480, 10, 600_000),
];

/// Imagens prontas: gerar cada uma, sem otimização, demora mais que tudo que se quer medir.
fn picture(size: Size, step: u32, make: fn(Size, u32) -> Pixels) -> Arc<Pixels> {
    type Key = (Size, u32, usize);
    static READY: Mutex<Option<HashMap<Key, Arc<Pixels>>>> = Mutex::new(None);
    let mut ready = READY.lock().unwrap_or_else(|e| e.into_inner());
    let key = (size, step % 6, make as usize);
    let made = ready.get_or_insert_default().entry(key);
    made.or_insert_with(|| Arc::new(make(size, step % 6)))
        .clone()
}

struct Bench {
    converter: Converter,
    encoder: Encoder,
    size: Size,
    step: u32,
    fps: u32,
}

impl Bench {
    fn new(gpu: &Gpu, size: Size, fps: u32, bitrate: u32, engine: Engine) -> Self {
        let settings = EncoderSettings { size, fps, bitrate };
        let encoder = Encoder::open(Some(gpu), settings, engine).unwrap();
        // Quem comprime no processador quer a imagem em memória comum.
        let converter = Converter::new(encoder.on_card().then_some(gpu));
        Self {
            converter,
            encoder,
            size,
            step: 0,
            fps,
        }
    }

    fn picture(&mut self) -> Frame {
        self.step += 1;
        let time = 7_000_000 + u64::from(self.step) * 1_000_000 / u64::from(self.fps);
        let frame = Frame {
            image: Image::Memory(picture(self.size, self.step, bars)),
            time_us: time,
        };
        self.converter
            .convert(&frame, self.size, Format::Nv12)
            .unwrap()
    }

    fn next(&mut self, keyframe: bool) -> (Frame, Vec<Encoded>) {
        let frame = self.picture();
        let out = self.encoder.encode(&frame, keyframe).unwrap();
        (frame, out)
    }
}

#[test]
fn ida_e_volta_em_todas_as_qualidades() {
    let gpu = Gpu::open().unwrap();
    for engine in ENGINES {
        for (width, height, fps, bitrate) in QUALITIES {
            let size = Size::new(width, height).canvas(Size::new(width, height));
            let mut bench = Bench::new(&gpu, size, fps, bitrate, engine);
            let mut decoder = Decoder::open(Some(&gpu), size, engine).unwrap();
            let (mut sent, mut worst, mut seen) = (Vec::new(), f64::MAX, 0);
            for i in 0..12 {
                let (frame, packets) = bench.next(false);
                sent.push(frame);
                for packet in packets {
                    let contents = h264::inspect(&packet.data).unwrap();
                    assert_eq!(contents.keyframe, packet.keyframe);
                    assert_eq!(packet.keyframe, i == 0, "só o primeiro é inteiro");
                    if packet.keyframe {
                        assert_eq!(contents.size, Some(size));
                    }
                    for image in decoder.decode(&packet.data, packet.time_us).unwrap() {
                        let original = sent.iter().find(|f| f.time_us == image.time_us).unwrap();
                        let (a, b) = (original.to_memory().unwrap(), image.to_memory().unwrap());
                        // Um quadro de outra hora não pode passar por este.
                        if let Some(other) = sent.iter().rev().find(|f| f.time_us < image.time_us) {
                            let other = likeness(&other.to_memory().unwrap(), &b).unwrap();
                            assert!(other < likeness(&a, &b).unwrap() - 10.0, "{other:.1} dB");
                        }
                        worst = likeness(&a, &b).unwrap().min(worst);
                        seen += 1;
                    }
                }
            }
            println!(
                "{engine:?} {width}x{height}@{fps}: {} (placa: {}), abriu na placa: {}, {seen}/12, pior {worst:.1} dB",
                bench.encoder.name(), bench.encoder.on_card(), decoder.on_card(),
            );
            assert!(seen >= 11, "{seen}");
            assert!(worst > 22.0, "{worst:.1} dB");
        }
    }
}

/// Numa tela parada o quadro seguinte demora um segundo: o primeiro não pode esperar por ele.
#[test]
fn a_primeira_imagem_sai_na_hora() {
    let gpu = Gpu::open().unwrap();
    for engine in ENGINES {
        for size in [Size::new(1280, 720), Size::new(1920, 1080)] {
            let packet = Bench::new(&gpu, size, 30, 2_000_000, engine).next(false).1;
            // Vários juntos: é com o PC ocupado que a imagem atrasa.
            let silent: usize = std::thread::scope(|scope| {
                let (gpu, data) = (&gpu, &packet[0].data);
                let try_some = move || {
                    let silent = (0..20).filter(|_| {
                        let mut decoder = Decoder::open(Some(gpu), size, engine).unwrap();
                        decoder.decode(data, 1).unwrap().is_empty()
                    });
                    silent.count()
                };
                let threads: Vec<_> = (0..6).map(|_| scope.spawn(try_some)).collect();
                threads.into_iter().map(|t| t.join().unwrap()).sum()
            });
            assert_eq!(silent, 0, "{engine:?} {size:?}");
        }
    }
}

#[test]
fn quadro_chave_so_quando_pedem() {
    let gpu = Gpu::open().unwrap();
    for engine in ENGINES {
        let mut bench = Bench::new(&gpu, Size::new(640, 360), 30, 800_000, engine);
        let keys: Vec<u64> = (0..60)
            .flat_map(|i| bench.next(i == 25 || i == 40).1)
            .enumerate()
            .filter(|(_, p)| p.keyframe && h264::inspect(&p.data).unwrap().keyframe)
            .map(|(i, _)| i as u64)
            .collect();
        assert_eq!(keys, [0, 25, 40], "{engine:?}");
    }
}

#[test]
fn muda_o_bitrate_sem_reabrir() {
    let gpu = Gpu::open().unwrap();
    let size = Size::new(1280, 720);
    let turns = [
        [4_000_000, 700_000, 8_000_000],
        [700_000, 1_400_000, 1_000_000],
    ];
    for (engine, rates) in ENGINES
        .into_iter()
        .flat_map(|e| turns.map(|rates| (e, rates)))
    {
        let mut bench = Bench::new(&gpu, size, 30, rates[0], engine);
        let mut keys = 0;
        for (turn, bitrate) in rates.into_iter().enumerate() {
            assert!(bench.encoder.set_bitrate(bitrate));
            let mut bytes = 0;
            for i in 0..60 {
                bench.step += 1;
                let time = u64::from(bench.step) * 33_333;
                let frame = Frame {
                    image: Image::Memory(picture(size, bench.step, storm)),
                    time_us: time,
                };
                let frame = bench.converter.convert(&frame, size, Format::Nv12).unwrap();
                for packet in bench.encoder.encode(&frame, false).unwrap() {
                    keys += usize::from(packet.keyframe);
                    // O primeiro segundo é da mudança.
                    bytes += if i >= 30 { packet.data.len() } else { 0 };
                }
            }
            let got = bytes * 8;
            println!(
                "{engine:?}, volta {turn}: pediu {} e deu {} kbps",
                bitrate / 1000,
                got / 1000
            );
            assert!(
                got < bitrate as usize * 13 / 10,
                "{engine:?}: {got} com {bitrate}"
            );
            assert!(
                got > bitrate as usize * 6 / 10,
                "{engine:?}: {got} com {bitrate}"
            );
        }
        println!("{engine:?}: {keys} quadro(s)-chave em 3 taxas");
        // Na Intel, cada troca de taxa custa um quadro-chave. Mais que isso seria recomeçar.
        assert!(keys <= 3);
    }
}

#[test]
fn tela_parada_gasta_quase_nada() {
    let gpu = Gpu::open().unwrap();
    for engine in ENGINES {
        let mut bench = Bench::new(&gpu, Size::new(1280, 720), 30, 2_000_000, engine);
        let still = bench.picture();
        let mut bytes = 0;
        for i in 0..90u64 {
            let frame = Frame {
                time_us: 9_000_000 + i * 33_333,
                ..still.clone()
            };
            let out = bench.encoder.encode(&frame, false).unwrap();
            if i >= 60 {
                bytes += out.iter().map(|p| p.data.len()).sum::<usize>();
            }
        }
        let kbps = bytes * 8 / 1000;
        println!("{engine:?}: parada a {kbps} kbps");
        // Nem um quinto da taxa pedida.
        assert!(kbps < 400, "{engine:?}: {kbps} kbps");
    }
}

/// Bytes ao acaso, sempre os mesmos.
fn noise(mut state: u64) -> impl FnMut() -> usize {
    move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 16) as usize
    }
}

/// O descompressor do Windows recebe dado estragado direto, sem a porta que filtra: pode dar
/// erro ou imagem feia, mas não pode derrubar nem travar.
#[test]
fn dado_estragado_nao_derruba_o_descompressor() {
    let gpu = Gpu::open().unwrap();
    let size = Size::new(640, 360);
    for engine in ENGINES {
        let mut bench = Bench::new(&gpu, size, 30, 1_000_000, engine);
        let clean: Vec<Encoded> = (0..40).flat_map(|i| bench.next(i % 10 == 0).1).collect();
        let mut random = noise(99);
        let (mut errors, mut images, mut refused) = (0, 0, 0);
        for round in 0..12 {
            let mut decoder = Decoder::open(Some(&gpu), size, engine).unwrap();
            for packet in &clean {
                let mut data = packet.data.clone();
                match round % 4 {
                    // Alguns bytes trocados no meio.
                    0 => {
                        for _ in 0..4 {
                            let at = random() % data.len();
                            data[at] = random() as u8;
                        }
                    }
                    // Cortado.
                    1 => data.truncate(random() % data.len()),
                    // Lixo puro com cara de quadro.
                    2 => {
                        data = [0, 0, 0, 1, 0x65].into();
                        data.extend((0..random() % 3000).map(|_| random() as u8));
                    }
                    // Quadros faltando.
                    _ if random().is_multiple_of(3) => continue,
                    _ => {}
                }
                refused += usize::from(h264::inspect(&data).is_err());
                match decoder.decode(&data, packet.time_us) {
                    Ok(frames) => images += frames.len(),
                    Err(_) => {
                        errors += 1;
                        decoder = Decoder::open(Some(&gpu), size, engine).unwrap();
                    }
                }
            }
        }
        println!("{engine:?}: {images} imagens, {errors} erros, a porta recusaria {refused}");
        assert!(gpu.check().is_ok());
        // E continua funcionando depois disso.
        let mut decoder = Decoder::open(Some(&gpu), size, engine).unwrap();
        let good: usize = clean
            .iter()
            .map(|p| decoder.decode(&p.data, p.time_us).unwrap().len())
            .sum();
        assert!(good + 1 >= clean.len());
    }
}
