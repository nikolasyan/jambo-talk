//! Uma chamada inteira, muda, montada como o programa final monta: dois PCs de mentira,
//! cada um com o seu [`Sound`], e uma rede que perde, atrasa e embaralha.

use std::{
    f32::consts::TAU,
    sync::{
        mpsc::{channel, Receiver, Sender},
        Arc, Mutex,
    },
    time::Duration,
};

use jambo_media::{
    call::{Event, Parts, Sound, Why},
    clock::Clock,
    codec::{Codec, CodecError, Decoder, Encoder, Kind, Packet},
    device::{Choice, DeviceError, DeviceId, Direction},
    fake::{FakeClock, FakeCodec, FakeDevices},
    loopback::Source as Capture,
    mic::{Denoiser, EchoCanceller, EchoMode, NoiseMode, Steps},
    mixer::Source,
    pcm::{Block, BLOCK, CHUNK_FRAMES},
    screen::{ScreenError, Shared},
};

/// O bastante pra qualquer PC lento; no normal, tudo responde em milissegundos.
const PATIENCE: Duration = Duration::from_secs(20);

struct Wire {
    seq: u32,
    time: u64,
    last: bool,
    data: Vec<u8>,
}

fn onto(wire: Sender<Wire>) -> impl FnMut(Packet) + Send + 'static {
    move |p| {
        let _ = wire.send(Wire {
            seq: p.seq,
            time: p.time,
            last: p.last,
            data: p.data.to_vec(),
        });
    }
}

fn deliver(wire: &Wire, to: &Source) {
    let packet = Packet {
        seq: wire.seq,
        time: wire.time,
        last: wire.last,
        data: &wire.data,
    };
    to.push(packet).unwrap();
}

/// A thread da voz olha ao menos a cada 20 ms se está no ar, e o que foi captado antes não sai. O
/// relógio daqui é de mentira e anda num instante: sem esta espera, a fala do teste cai toda no
/// "antes".
fn settle() {
    std::thread::sleep(Duration::from_millis(100));
}

struct Pc {
    devices: FakeDevices,
    clock: Arc<FakeClock>,
    sound: Sound,
    sent: Receiver<Wire>,
    events: Receiver<Event>,
    /// Quanto o tom do microfone já andou, em amostras.
    phase: usize,
}

impl Pc {
    fn new(clock: Arc<FakeClock>, codec: Arc<dyn Codec>, steps: Steps) -> Self {
        let devices = FakeDevices::default();
        devices.plug(Direction::Input, "mic");
        devices.plug(Direction::Output, "caixa");
        let (wire, sent) = channel();
        let (say, events) = channel();
        let parts = Parts {
            devices: Arc::new(devices.clone()),
            codec,
            clock: clock.clone(),
            steps,
        };
        let say = Mutex::new(say);
        let sound = Sound::start(parts, onto(wire), move |event| {
            let _ = say.lock().unwrap().send(event);
        })
        .unwrap();
        sound.mic().set_muted(false);
        Self {
            devices,
            clock,
            sound,
            sent,
            events,
            phase: 0,
        }
    }

    fn usual() -> Self {
        let clock = Arc::new(FakeClock::default());
        clock.set(50_000_000);
        Self::new(clock, Arc::new(FakeCodec), Steps::default())
    }

    fn open(&self) {
        self.sound.set_input(Some(Choice::Default), 1);
        self.sound.set_output(Some(Choice::Default), 1);
        for _ in 0..2 {
            let event = self.event();
            assert!(
                matches!(
                    event,
                    Event::Opened {
                        why: Why::Asked,
                        ..
                    }
                ),
                "{event:?}"
            );
        }
        settle();
    }

    /// O próximo aviso. As alturas do som da tela vêm a cada 10 s, e não são um.
    fn event(&self) -> Event {
        loop {
            let event = self.events.recv_timeout(PATIENCE).unwrap();
            if !matches!(event, Event::ScreenLevels { .. }) {
                return event;
            }
        }
    }

    /// Anda o relógio até o próximo aviso: quem cuida dos aparelhos conta o tempo por ele.
    fn event_later(&self) -> Event {
        for _ in 0..400 {
            self.clock.advance(500_000);
            if let Ok(event) = self.events.recv_timeout(Duration::from_millis(50)) {
                return event;
            }
        }
        panic!("nenhum aviso");
    }

    /// 10 ms de um tom no microfone.
    fn speak(&mut self, level: f32) {
        let block: Vec<f32> = (0..BLOCK)
            .map(|i| level * (TAU * 440.0 * ((self.phase + i) % 48_000) as f32 / 48_000.0).sin())
            .collect();
        self.phase += BLOCK;
        self.devices.speak("mic", &block, self.clock.now());
    }

    /// Fala por estes blocos, com a caixa tocando ao lado e o tempo andando.
    fn talk(&mut self, blocks: usize, level: f32) {
        for _ in 0..blocks {
            self.clock.advance(10_000);
            self.listen();
            self.speak(level);
        }
    }

    fn packet(&self) -> Wire {
        self.sent.recv_timeout(PATIENCE).unwrap()
    }

    fn listen(&self) -> Vec<f32> {
        self.devices.listen("caixa", BLOCK, self.clock.now())
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, s| peak.max(s.abs()))
}

fn dice(n: u32) -> u32 {
    let x = n.wrapping_mul(2_654_435_761) ^ 0x5bd1;
    (x ^ (x >> 15)).wrapping_mul(2_246_822_519) >> 16
}

#[test]
fn a_voz_vai_de_um_pc_ao_outro_com_a_rede_perdendo() {
    let (mut ana, bia) = (Pc::usual(), Pc::usual());
    // Cada PC tem a sua hora: só a do mesmo remetente se compara.
    bia.clock.set(900_000_000);
    ana.open();
    bia.open();
    let from_ana = bia.sound.add(Kind::Voice).unwrap();

    let mut on_the_way: Vec<(u32, Wire)> = Vec::new();
    let (mut lost, mut heard) = (0, Vec::new());
    for block in 0..2_000_u32 {
        ana.clock.advance(10_000);
        bia.clock.advance(10_000);
        ana.listen();
        ana.speak(0.3);
        if block % 2 == 1 {
            let packet = ana.packet();
            // 5% se perde, e cada um demora de 20 a 60 ms: chegam fora de ordem.
            if dice(packet.seq) % 100 < 5 {
                lost += 1;
            } else {
                on_the_way.push((block + 2 + dice(packet.seq + 9_999) % 5, packet));
            }
        }
        on_the_way.retain(|(when, packet)| {
            if *when <= block {
                deliver(packet, &from_ana);
            }
            *when > block
        });
        heard.extend(bia.listen());
    }

    let own = ana.sound.mic().level();
    let stats = from_ana.stats();
    assert!(lost > 30);
    assert!(
        stats.hidden.abs_diff(lost) <= 5,
        "{lost} perdidos, {stats:?}"
    );
    assert!(stats.delay < 110, "{stats:?}");
    // Depois de começar, nunca some por mais de 10 ms nem passa do que foi falado.
    let quiet = heard[96_000..].chunks(BLOCK * 2).filter(|b| peak(b) < 0.1);
    assert!(quiet.count() <= 2);
    assert!(peak(&heard) < 0.33, "{}", peak(&heard));
    assert!(
        (from_ana.level() + 13.5).abs() < 1.5,
        "{}",
        from_ana.level()
    );
    assert!(own > -15.0, "{own}");

    // Mudo: acaba avisando que é pausa, e o outro lado cala sem inventar som.
    ana.sound.mic().set_muted(true);
    let hidden = from_ana.stats().hidden;
    on_the_way.sort_by_key(|(_, p)| p.seq);
    on_the_way.iter().for_each(|(_, p)| deliver(p, &from_ana));
    let mut silent = Vec::new();
    for block in 0..100 {
        ana.clock.advance(10_000);
        bia.clock.advance(10_000);
        ana.listen();
        ana.speak(0.3);
        if block == 1 {
            let last = ana.packet();
            assert!(last.last);
            deliver(&last, &from_ana);
        }
        silent = bia.listen();
    }
    assert_eq!(peak(&silent), 0.0);
    assert!(ana.sent.try_recv().is_err(), "mudo não manda nada");
    assert!(from_ana.stats().hidden <= hidden + 1);
}

#[test]
fn microfone_que_cai_so_volta_ao_ar_com_pedido() {
    let mut pc = Pc::usual();
    pc.open();
    // Três blocos: meio pacote fica pra trás.
    pc.talk(3, 0.3);
    pc.packet();
    pc.devices.unplug("mic");
    let lost = pc.event_later();
    assert!(
        matches!(&lost, Event::Lost { device, .. } if device.id.0 == "mic"),
        "{lost:?}"
    );
    let none = pc.event_later();
    let expected = Event::Missing {
        direction: Direction::Input,
        ask: 1,
        error: DeviceError::NoDevice,
    };
    assert_eq!(none, expected);
    assert!(pc.sound.mic().stopped());

    // Pedir pra voltar sem nenhum aberto não vale pro que abrir depois.
    pc.sound.mic().resume();
    pc.devices.plug(Direction::Input, "mic");
    let back = pc.event_later();
    assert!(
        matches!(
            back,
            Event::Opened {
                why: Why::Recovered,
                ..
            }
        ),
        "{back:?}"
    );
    assert!(pc.sound.mic().stopped());
    pc.talk(10, 0.3);
    let waited = pc.sent.recv_timeout(Duration::from_millis(300));
    assert!(waited.is_err(), "falou sem a pessoa saber");
    pc.sound.mic().resume();
    settle();
    pc.talk(4, 0.3);
    pc.packet();
}

/// Fechar pode levar segundos, se outro aparelho estiver abrindo. A voz para na hora.
#[test]
fn sair_cala_antes_de_o_aparelho_fechar() {
    let mut pc = Pc::usual();
    pc.open();
    pc.talk(2, 0.3);
    pc.packet();
    assert!(pc.sound.mic().on_air());
    pc.sound.set_input(None, 2);
    assert!(!pc.sound.mic().on_air(), "ainda no ar");
    // Fechado de vez, o próximo microfone pode falar.
    pc.sound.set_input(Some(Choice::Default), 1);
    pc.event();
    for _ in 0..200 {
        if pc.sound.mic().on_air() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    settle();
    pc.talk(3, 0.3);
    pc.packet();
}

/// Sem ninguém dizer nada, o microfone abre calado.
#[test]
fn o_som_nasce_mudo_e_o_aviso_diz_de_que_pedido_e() {
    let devices = FakeDevices::default();
    devices.plug(Direction::Input, "mic");
    let ((wire, sent), (say, events)) = (channel(), channel());
    let parts = Parts {
        devices: Arc::new(devices.clone()),
        codec: Arc::new(FakeCodec),
        clock: Arc::new(FakeClock::default()),
        steps: Steps::default(),
    };
    let say = Mutex::new(say);
    let sound = Sound::start(parts, onto(wire), move |event| {
        let _ = say.lock().unwrap().send(event);
    })
    .unwrap();
    sound.set_input(Some(Choice::Default), 7);
    let opened = events.recv_timeout(PATIENCE).unwrap();
    assert!(matches!(opened, Event::Opened { ask: 7, .. }), "{opened:?}");
    for _ in 0..10 {
        devices.speak("mic", &[0.5; BLOCK], 0);
    }
    assert!(sent.recv_timeout(Duration::from_millis(300)).is_err());
    sound.set_input(Some(Choice::Only(DeviceId("x".into()))), 8);
    let refused = events.recv_timeout(PATIENCE).unwrap();
    assert!(
        matches!(refused, Event::Refused { ask: 8, .. }),
        "{refused:?}"
    );
}

/// Soltar tudo de dentro do `send`, com o microfone ainda captando.
#[test]
fn depois_de_sair_nao_sai_mais_nenhum_pacote() {
    let devices = FakeDevices::default();
    devices.plug(Direction::Input, "mic");
    devices.plug(Direction::Output, "caixa");
    let clock = Arc::new(FakeClock::default());
    clock.set(50_000_000);
    let held: Arc<Mutex<Option<Sound>>> = Arc::default();
    let ((sent, packets), (say, events)) = (channel(), channel());
    let (inside, mic, time, say) = (
        held.clone(),
        devices.clone(),
        clock.clone(),
        Mutex::new(say),
    );
    let parts = Parts {
        devices: Arc::new(devices.clone()),
        codec: Arc::new(FakeCodec),
        clock: clock.clone(),
        steps: Steps::default(),
    };
    let talk = |devices: &FakeDevices, clock: &FakeClock| {
        clock.advance(10_000);
        devices.listen("caixa", BLOCK, clock.now());
        devices.speak("mic", &[0.3; BLOCK], clock.now());
    };
    let sound = Sound::start(
        parts,
        move |_| {
            (0..16).for_each(|_| talk(&mic, &time));
            let sound = inside.lock().unwrap().take();
            drop(sound);
            let _ = sent.send(());
        },
        move |event| {
            let _ = say.lock().unwrap().send(event);
        },
    )
    .unwrap();
    sound.mic().set_muted(false);
    sound.set_input(Some(Choice::Default), 1);
    sound.set_output(Some(Choice::Default), 1);
    *held.lock().unwrap() = Some(sound);
    for _ in 0..2 {
        events.recv_timeout(PATIENCE).unwrap();
    }
    settle();
    (0..4).for_each(|_| talk(&devices, &clock));
    packets.recv_timeout(PATIENCE).unwrap();
    // A thread acaba, e o canal fecha sem mais nada dentro.
    let after = packets.recv_timeout(PATIENCE);
    assert_eq!(after, Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
}

#[test]
fn sem_saida_a_voz_nao_atrasa() {
    let mut pc = Pc::usual();
    pc.open();
    pc.talk(10, 0.3);
    pc.sound.set_output(None, 2);
    std::thread::sleep(Duration::from_millis(400));
    while pc.sent.try_recv().is_ok() {}
    // Sem caixa pra ouvir, cada pacote sai com o segundo bloco dele.
    for _ in 0..20 {
        for _ in 0..2 {
            pc.clock.advance(10_000);
            pc.speak(0.3);
        }
        let packet = pc
            .sent
            .recv_timeout(Duration::from_secs(2))
            .expect("atrasou");
        assert!(pc.clock.now() - packet.time <= 20_000);
    }
}

#[test]
fn o_dito_no_mudo_nao_sai_ao_voltar() {
    let mut pc = Pc::usual();
    pc.open();
    pc.talk(10, 0.0);
    pc.sound.mic().set_muted(true);
    pc.talk(4, 0.0);
    std::thread::sleep(Duration::from_millis(100));
    while pc.sent.try_recv().is_ok() {}
    // A caixa atrasa, e estes blocos ficam esperando por ela.
    for _ in 0..3 {
        pc.clock.advance(10_000);
        pc.speak(0.5);
    }
    pc.clock.advance(10_000);
    pc.speak(0.0);
    pc.sound.mic().set_muted(false);
    std::thread::sleep(Duration::from_millis(100));
    pc.talk(8, 0.0);
    let loud = |wire: &Wire| wire.data.iter().any(|b| b & 127 > 40);
    let mut count = 0;
    while let Ok(wire) = pc.sent.recv_timeout(Duration::from_millis(300)) {
        assert!(!loud(&wire), "o que foi dito no mudo saiu");
        count += 1;
    }
    assert!(count > 0, "não voltou a falar");
}

/// O driver diz uma hora no futuro, uma vez só.
#[test]
fn hora_errada_do_driver_nao_empurra_a_voz() {
    let mut pc = Pc::usual();
    pc.open();
    pc.talk(10, 0.3);
    settle();
    let future = pc.clock.now() + 1_000_000;
    pc.devices.speak("mic", &[0.3; BLOCK], future);
    pc.talk(20, 0.3);
    std::thread::sleep(Duration::from_millis(100));
    let now = pc.clock.now();
    let mut count = 0;
    while let Ok(wire) = pc.sent.try_recv() {
        // O bloco a mais é som de verdade: a conta pode andar até os 10 ms dele.
        let ahead = wire.time.saturating_sub(now);
        assert!(ahead <= 10_000, "{ahead} no futuro");
        count += 1;
    }
    assert!(count >= 14, "{count}");
}

/// O programa final pode reagir a um aviso desligando tudo ali mesmo.
#[test]
fn soltar_o_som_dentro_de_um_aviso_nao_trava() {
    let devices = FakeDevices::default();
    devices.plug(Direction::Output, "caixa");
    let held: Arc<Mutex<Option<Sound>>> = Arc::default();
    let (done, finished) = channel();
    let (inside, done) = (held.clone(), Mutex::new(done));
    let parts = Parts {
        devices: Arc::new(devices.clone()),
        codec: Arc::new(FakeCodec),
        clock: Arc::new(FakeClock::default()),
        steps: Steps::default(),
    };
    let sound = Sound::start(
        parts,
        |_| {},
        move |_| {
            let sound = inside.lock().unwrap().take();
            drop(sound);
            let _ = done.lock().unwrap().send(());
        },
    )
    .unwrap();
    *held.lock().unwrap() = Some(sound);
    let guard = held.lock().unwrap();
    guard.as_ref().unwrap().set_output(Some(Choice::Default), 1);
    drop(guard);
    finished.recv_timeout(PATIENCE).expect("travou");
}

#[test]
fn trocar_de_saida_no_meio_nao_perde_a_voz_nem_toca_nas_duas() {
    let pc = Pc::usual();
    pc.open();
    pc.devices.plug(Direction::Output, "fone");
    let source = pc.sound.add(Kind::Voice).unwrap();
    let mut encoder = FakeCodec.encoder(Kind::Voice).unwrap();
    let mut data = vec![0; 1_200];
    let size = encoder.encode(&[0.2; 960], &mut data).unwrap();
    let (mut both, mut gap) = (0, 0);
    for block in 0..200_u32 {
        pc.clock.advance(10_000);
        if block % 2 == 0 {
            let packet = Packet {
                seq: block / 2,
                time: u64::from(block) * 10_000,
                last: false,
                data: &data[..size],
            };
            source.push(packet).unwrap();
        }
        if block == 100 {
            let fone = Choice::Only(DeviceId("fone".into()));
            pc.sound.set_output(Some(fone), 2);
            // Aqui as duas ficam abertas por um instante.
            let event = pc.event();
            assert!(matches!(event, Event::Opened { device, .. } if device.id.0 == "fone"));
        }
        let now = pc.clock.now();
        let old = peak(&pc.devices.listen("caixa", BLOCK, now)) > 0.1;
        let new = peak(&pc.devices.listen("fone", BLOCK, now)) > 0.1;
        both += u32::from(old && new);
        gap += u32::from(block > 40 && !old && !new);
    }
    assert_eq!(both, 0, "tocou nas duas");
    assert!(gap <= 1, "{gap} pedaços calados");
    assert_eq!(source.stats().hidden, 0);
    assert!(pc.listen().is_empty(), "a de antes fechou");

    // Calar tudo vale na hora: o volume desce em 10 ms, e o limitador segura o último.
    pc.sound.set_silenced(true);
    pc.devices.listen("fone", BLOCK, pc.clock.now());
    let after = pc.devices.listen("fone", BLOCK, pc.clock.now());
    assert_eq!(peak(&after[96..]), 0.0);
}

/// Anota a referência que recebeu antes de cada pedaço do microfone.
struct Spy(Sender<Vec<f32>>, Vec<f32>);

impl EchoCanceller for Spy {
    fn reference(&mut self, far: &Block, _: u64) {
        self.1.push(far[BLOCK / 2]);
    }
    fn process(&mut self, _: &mut Block, _: u64) {
        let _ = self.0.send(std::mem::take(&mut self.1));
    }
    fn reset(&mut self) {}
}

#[test]
fn o_eco_ouve_a_caixa_inteira_e_avisa_quando_nao_da() {
    for whole in [true, false] {
        let (spy, seen) = channel();
        let clock = Arc::new(FakeClock::default());
        let steps = Steps {
            echo: Box::new(Spy(spy, Vec::new())),
            ..Steps::default()
        };
        let mut pc = Pc::new(clock, Arc::new(FakeCodec), steps);
        if !whole {
            pc.devices.refuse_loopback(Some(DeviceError::Busy));
        }
        // Outro programa toca na mesma caixa.
        pc.devices.set_other_program(0.25);
        pc.sound.set_output(Some(Choice::Default), 1);
        if !whole {
            assert_eq!(pc.event(), Event::PartialEcho(DeviceError::Busy));
        }
        pc.event();
        pc.sound.set_input(Some(Choice::Default), 1);
        pc.event();
        let mut references = Vec::new();
        for _ in 0..20 {
            pc.clock.advance(10_000);
            pc.listen();
            pc.speak(0.1);
            references.extend(seen.recv_timeout(PATIENCE).unwrap());
        }
        assert!(references.len() >= 19, "{}", references.len());
        let expected = if whole { 0.25 } else { 0.0 };
        assert!(references.iter().all(|r| *r == expected), "{references:?}");
    }
}

/// De fone não há eco, e tirar o que não existe come a fala.
#[test]
fn de_fone_o_eco_nao_entra_em_acao_a_nao_ser_que_a_pessoa_peca() {
    let (spy, seen) = channel();
    let steps = Steps {
        echo: Box::new(Spy(spy, Vec::new())),
        ..Steps::default()
    };
    let mut pc = Pc::new(Arc::new(FakeClock::default()), Arc::new(FakeCodec), steps);
    pc.devices.set_headphones("caixa");
    pc.sound.set_output(Some(Choice::Default), 1);
    pc.event();
    pc.sound.set_input(Some(Choice::Default), 1);
    pc.event();
    let talk = |pc: &mut Pc| {
        for _ in 0..10 {
            pc.clock.advance(10_000);
            pc.listen();
            pc.speak(0.1);
        }
    };
    talk(&mut pc);
    assert!(seen.recv_timeout(Duration::from_millis(300)).is_err());
    pc.sound.mic().set_echo(EchoMode::Always);
    talk(&mut pc);
    assert!(seen.recv_timeout(PATIENCE).is_ok());
}

/// O supressor forte num PC que não dá conta dele: a voz segue, e a pessoa fica sabendo.
#[test]
fn quando_o_supressor_forte_desiste_vem_um_aviso_so() {
    struct Tired(u32);
    impl Denoiser for Tired {
        fn process(&mut self, _: &mut Block, mode: NoiseMode) {
            let strong = mode == NoiseMode::Strong;
            self.0 = if strong { self.0 + 1 } else { 0 };
        }
        fn reset(&mut self) {}
        fn gave_up(&self) -> bool {
            self.0 > 3
        }
    }
    let steps = Steps {
        noise: Box::new(Tired(0)),
        ..Steps::default()
    };
    let mut pc = Pc::new(Arc::new(FakeClock::default()), Arc::new(FakeCodec), steps);
    pc.sound.mic().set_noise(NoiseMode::Strong);
    pc.sound.set_input(Some(Choice::Default), 1);
    pc.event();
    let talk = |pc: &mut Pc| {
        for _ in 0..10 {
            pc.clock.advance(10_000);
            pc.speak(0.1);
        }
    };
    talk(&mut pc);
    assert_eq!(pc.event(), Event::NoiseGaveUp);
    talk(&mut pc);
    pc.sound.mic().set_noise(NoiseMode::Standard);
    talk(&mut pc);
    assert_eq!(pc.event(), Event::NoiseBack, "sem repetir o primeiro");
}

#[test]
fn a_tela_vai_com_som_e_e_cortada_se_levar_a_voz() {
    let pc = Pc::usual();
    pc.open();
    let friend = pc.sound.add(Kind::Voice).unwrap();
    let (wire, sent) = channel();
    let _sharing = pc.sound.share(7, Shared::Screen, onto(wire)).unwrap();
    // Este processo é o app: tudo, menos ele.
    let me = Capture::AllExcept(std::process::id());
    assert_eq!(pc.devices.screen_source(), Some(me));

    let mut encoder = FakeCodec.encoder(Kind::Voice).unwrap();
    let (mut data, mut noise, mut voice) = (vec![0; 1_200], 1_u32, 0.0_f32);
    let mut next = move || {
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        noise as f32 / u32::MAX as f32 - 0.5
    };
    let mut cut_at = None;
    for packet in 0..800_u32 {
        // A voz é um chiado abafado, diferente a cada instante.
        let pcm: Vec<f32> = (0..CHUNK_FRAMES)
            .map(|_| {
                voice += (next() - voice) * 0.2;
                voice
            })
            .collect();
        let size = encoder.encode(&pcm, &mut data).unwrap();
        let time = u64::from(packet) * 20_000;
        let data = &data[..size];
        let (seq, last) = (packet, false);
        friend
            .push(Packet {
                seq,
                time,
                last,
                data,
            })
            .unwrap();
        let mut played = Vec::new();
        for _ in 0..2 {
            pc.clock.advance(10_000);
            played.extend(pc.listen());
        }
        // Nos primeiros 8 s a tela só tem o jogo. Depois, um mixer devolve a voz junto.
        let leak = if packet < 400 { 0.0 } else { 0.5 };
        let chunk: Vec<f32> = played.iter().map(|s| next() * 0.3 + s * leak).collect();
        if !pc.devices.screen(&chunk, pc.clock.now()) {
            cut_at = Some(packet);
            break;
        }
        assert!(!sent.recv_timeout(PATIENCE).unwrap().last);
    }
    let cut_at = cut_at.expect("a voz vazou e ninguém viu");
    assert!((400..700).contains(&cut_at), "{cut_at}");
    assert!(matches!(pc.event(), Event::ScreenLeak { share: 7, .. }));
    assert!(sent.recv_timeout(PATIENCE).unwrap().last);
    assert!(sent.try_recv().is_err());
    // Nem que a captura insista.
    assert!(!pc.devices.screen(&[0.1; CHUNK_FRAMES * 2], pc.clock.now()));
}

/// Programas baixos e fone alto: quem compartilha ouve bem, e a galera quase nada.
#[test]
fn a_tela_baixa_demais_sobe_antes_de_sair() {
    let pc = Pc::usual();
    let (wire, sent) = channel();
    let _sharing = pc.sound.share(7, Shared::Screen, onto(wire)).unwrap();
    let mut heights = Vec::new();
    for chunk in 0..500_u64 {
        // -60 dB, com o lado trocando pra não ser um som parado.
        let quiet: Vec<f32> = (0..CHUNK_FRAMES * 2)
            .map(|i| if i / 200 % 2 == 0 { 0.001 } else { -0.001 })
            .collect();
        pc.devices.screen(&quiet, chunk * 20_000);
        let packet = sent.recv_timeout(PATIENCE).unwrap();
        let mut heard = vec![0.0; CHUNK_FRAMES * 2];
        let mut decoder = FakeCodec.decoder(Kind::Screen).unwrap();
        decoder.decode(&packet.data, &mut heard).unwrap();
        heights.push(heard.iter().fold(0f32, |max, s| max.max(s.abs())));
    }
    assert!(heights[0] < 0.002, "{}", heights[0]);
    assert!((0.025..0.04).contains(&heights[499]), "{}", heights[499]);
}

/// Trocar de janela abre a captura nova antes de soltar a antiga: só a nova tem vigia.
#[test]
fn a_captura_nova_para_a_de_antes() {
    let pc = Pc::usual();
    let (first, old) = channel();
    let (second, new) = channel();
    let chunk = [0.03; CHUNK_FRAMES * 2];
    let _old = pc.sound.share(7, Shared::Screen, onto(first)).unwrap();
    pc.devices.screen(&chunk, 0);
    assert!(!old.recv_timeout(PATIENCE).unwrap().last);
    let _new = pc.sound.share(7, Shared::Screen, onto(second)).unwrap();
    // A primeira volta ainda pode levar as duas; daí em diante, só a nova.
    pc.devices.screen(&chunk, 20_000);
    pc.devices.screen(&chunk, 40_000);
    pc.devices.screen(&chunk, 60_000);
    assert_eq!(old.try_iter().filter(|p| p.last).count(), 1);
    assert_eq!(new.try_iter().filter(|p| !p.last).count(), 3);
    assert!(pc.events.try_recv().is_err());
}

/// O cancelador precisa ouvir a caixa antes do microfone, e não o contrário.
#[test]
fn o_microfone_espera_o_som_da_caixa_da_mesma_hora() {
    let (spy, seen) = channel();
    let steps = Steps {
        echo: Box::new(Spy(spy, Vec::new())),
        ..Steps::default()
    };
    let mut pc = Pc::new(Arc::new(FakeClock::default()), Arc::new(FakeCodec), steps);
    pc.clock.set(50_000_000);
    pc.open();
    // A caixa só disse até a hora em que este bloco começa: ainda falta a dele.
    pc.devices.listen("caixa", BLOCK, pc.clock.now() - 10_000);
    std::thread::sleep(Duration::from_millis(60));
    pc.speak(0.1);
    let early = seen.recv_timeout(Duration::from_millis(200));
    assert!(early.is_err(), "não esperou");
    pc.listen();
    assert_eq!(seen.recv_timeout(PATIENCE).unwrap().len(), 2);
    // Mas não pra sempre: se a caixa não disser nada, a voz vai assim mesmo.
    for _ in 0..4 {
        pc.clock.advance(10_000);
        pc.speak(0.1);
    }
    assert!(seen.recv_timeout(PATIENCE).unwrap().is_empty());
}

#[test]
fn sem_separar_o_som_a_tela_vai_muda_com_o_motivo() {
    let pc = Pc::usual();
    let share = |what| pc.sound.share(7, what, |_| {}).err();
    assert_eq!(share(Shared::Window(1)), Some(ScreenError::WindowClosed));
    pc.devices.refuse_screen(Some("velho demais".into()));
    let expected = ScreenError::NotSeparated("velho demais".into());
    assert_eq!(share(Shared::Screen), Some(expected));
    pc.devices.refuse_screen(None);

    let _sharing = pc.sound.share(7, Shared::Screen, |_| {}).unwrap();
    assert!(!pc.devices.screen(&[], 0));
    assert_eq!(pc.event(), Event::ScreenLost { share: 7 });
}

#[test]
fn se_so_a_referencia_do_eco_cair_ela_volta_e_ha_aviso() {
    let pc = Pc::usual();
    pc.open();
    pc.clock.advance(20_000_000);
    pc.devices.drop_loopback();
    assert!(matches!(pc.event_later(), Event::Lost { .. }));
    let back = pc.event_later();
    assert!(
        matches!(
            back,
            Event::Opened {
                why: Why::Recovered,
                ..
            }
        ),
        "{back:?}"
    );
    assert_eq!(pc.devices.open().len(), 2);

    // Caiu de novo assim que abriu: a chamada segue sem ela, e a pessoa sabe.
    pc.devices.drop_loopback();
    assert!(matches!(pc.event_later(), Event::Lost { .. }));
    assert!(matches!(pc.event_later(), Event::PartialEcho(_)));
    assert!(matches!(pc.event_later(), Event::Opened { .. }));
    assert_eq!(pc.devices.open().len(), 2);

    // Quem fecha e escolhe de novo ganha outra chance.
    pc.sound.set_output(None, 2);
    pc.sound.set_output(Some(Choice::Default), 3);
    assert_eq!(pc.event_later(), Event::FullEcho);
    assert!(matches!(pc.event_later(), Event::Opened { ask: 3, .. }));
}

/// Falha ao comprimir enquanto o som passa de um nível.
struct Fragile;

impl Codec for Fragile {
    fn encoder(&self, _: Kind) -> Result<Box<dyn Encoder>, CodecError> {
        Ok(Box::new(Fragile))
    }
    fn decoder(&self, _: Kind) -> Result<Box<dyn Decoder>, CodecError> {
        Err(CodecError("sem descompressor".into()))
    }
}

impl Encoder for Fragile {
    fn encode(&mut self, pcm: &[f32], _: &mut [u8]) -> Result<usize, CodecError> {
        if peak(pcm) > 0.5 {
            return Err(CodecError("alto demais".into()));
        }
        Ok(1)
    }
}

#[test]
fn compressao_que_falha_avisa_uma_vez_e_a_voz_segue() {
    let clock = Arc::new(FakeClock::default());
    let mut pc = Pc::new(clock, Arc::new(Fragile), Steps::default());
    pc.open();
    assert!(pc.sound.add(Kind::Voice).is_err());
    for level in [0.8, 0.8, 0.8, 0.8, 0.1, 0.1, 0.1, 0.1] {
        pc.clock.advance(10_000);
        pc.listen();
        pc.speak(level);
    }
    // Quem ouve percebe a perda pela numeração.
    assert!(pc.packet().seq >= 2);
    assert_eq!(
        pc.event(),
        Event::EncodeFailed(CodecError("alto demais".into()))
    );
    // E, quando volta, o aviso sai da tela.
    assert_eq!(pc.event(), Event::EncodeBack);
    assert!(pc.events.try_recv().is_err());
}

#[test]
fn trocar_pra_uma_saida_que_da_pra_escutar_tira_o_aviso_do_eco() {
    let pc = Pc::usual();
    pc.devices.refuse_loopback(Some(DeviceError::Busy));
    pc.sound.set_output(Some(Choice::Default), 1);
    assert_eq!(pc.event(), Event::PartialEcho(DeviceError::Busy));
    assert!(matches!(pc.event(), Event::Opened { ask: 1, .. }));
    pc.devices.refuse_loopback(None);
    pc.devices.plug(Direction::Output, "outra");
    pc.sound
        .set_output(Some(Choice::Only(DeviceId("outra".into()))), 2);
    assert_eq!(pc.event(), Event::FullEcho);
    assert!(matches!(pc.event(), Event::Opened { ask: 2, .. }));
}

/// Meio segundo de um som do app.
fn ding() -> Arc<[f32]> {
    vec![0.2; 24_000 * 2].into()
}

#[test]
fn som_curto_toca_mesmo_com_o_audio_desligado_e_avisa_o_fim() {
    let pc = Pc::usual();
    pc.sound.set_output(Some(Choice::Default), 1);
    pc.event();
    pc.sound.set_silenced(true);
    assert!(pc.sound.play(9, ding()));
    let mut loud = 0;
    for _ in 0..60 {
        pc.clock.advance(10_000);
        let heard = pc.listen();
        loud += heard.iter().filter(|s| (**s - 0.2).abs() < 0.001).count();
    }
    // O limitador segura 1 ms.
    assert!((47_900..=48_000).contains(&loud), "{loud}");
    let end = |whole| Event::Played { number: 9, whole };
    assert_eq!(pc.event(), end(true));

    // Sem saída, quem pediu fica sabendo.
    pc.sound.set_output(None, 2);
    std::thread::sleep(Duration::from_millis(300));
    assert!(pc.sound.play(9, ding()));
    assert_eq!(pc.event(), end(false));
}

#[test]
fn um_aviso_novo_pode_cortar_o_anterior() {
    let pc = Pc::usual();
    pc.sound.set_output(Some(Choice::Default), 1);
    pc.event();
    assert!(pc.sound.play(9, ding()));
    for _ in 0..5 {
        pc.clock.advance(10_000);
        pc.listen();
    }
    pc.sound.cut(9);
    let mut last = 1.0;
    for _ in 0..5 {
        pc.clock.advance(10_000);
        last = peak(&pc.listen());
    }
    assert_eq!(last, 0.0);
    let cut = Event::Played {
        number: 9,
        whole: false,
    };
    assert_eq!(pc.event(), cut);
}

/// Alto com um grito junto, não pode passar do teto.
#[test]
fn som_curto_junto_com_a_voz_nao_estoura() {
    let pc = Pc::usual();
    pc.sound.set_output(Some(Choice::Default), 1);
    pc.event();
    let source = pc.sound.add(Kind::Voice).unwrap();
    source.set_volume(4.0);
    let mut encoder = FakeCodec.encoder(Kind::Voice).unwrap();
    let mut data = vec![0; 1_000];
    let size = encoder.encode(&[0.9; 960], &mut data).unwrap();
    for number in 0..4 {
        assert!(pc.sound.play(number, ding()));
    }
    let mut top = 0.0_f32;
    for block in 0..60_u32 {
        pc.clock.advance(10_000);
        if block % 2 == 0 {
            let packet = Packet {
                seq: block / 2,
                time: u64::from(block) * 10_000,
                last: false,
                data: &data[..size],
            };
            source.push(packet).unwrap();
        }
        top = top.max(peak(&pc.listen()));
    }
    assert!((0.9..=0.981).contains(&top), "{top}");
}

#[test]
fn soltar_fecha_os_aparelhos() {
    let pc = Pc::usual();
    pc.open();
    let _friend = pc.sound.add(Kind::Voice).unwrap();
    let devices = pc.devices.clone();
    assert_eq!(devices.open().len(), 2);
    pc.sound.set_input(None, 2);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(devices.open(), ["caixa"]);
    assert_eq!(pc.sound.mic().level(), -100.0);
    drop(pc);
    assert!(devices.open().is_empty());
}
