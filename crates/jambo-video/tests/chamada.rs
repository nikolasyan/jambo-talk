//! O caminho inteiro, como o programa final usa: uma fonte, duas compressões, a "rede" no
//! meio e quem recebe do outro lado. A fonte é de mentira e a imagem é gerada.
#![cfg(windows)]

use std::{
    cell::Cell,
    collections::HashMap,
    sync::{mpsc, Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use jambo_video::{
    h264, likeness, now_us, pattern::bars, Broadcast, Delivery, Engine, Format, Frame, Gpu,
    Graphics, Image, Lane, LaneSettings, Next, Packet, Pause, Pixels, Preview, Reject, Seen, Sent,
    Size, Source, VideoError, Watch,
};

const GOOD: LaneSettings = LaneSettings {
    max: Size::new(1280, 720),
    fps: 30,
    bitrate: 2_000_000,
};
const LIGHT: LaneSettings = LaneSettings {
    max: Size::new(854, 480),
    fps: 10,
    bitrate: 600_000,
};

const MINE: Preview = Preview {
    max: Size::new(1280, 720),
    fps: 30,
    delivery: Delivery::Memory,
};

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

/// Um teste de cada vez: juntos, disputam a placa e as medidas de tempo não valem.
fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

/// O que o teste manda a fonte fazer.
#[derive(Default)]
struct Script {
    size: Option<Size>,
    still: bool,
    pause: Option<Pause>,
    fail: Option<VideoError>,
    /// Quanto o Windows demora pra abrir ela.
    slow: Duration,
    opened: u32,
    /// Quantas vezes foi solta.
    closed: u32,
    /// Quantas vezes perguntaram se tinha algo novo.
    asked: u32,
    tuned: Vec<(Size, u32)>,
    fps: u32,
    step: u32,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Script>>);

impl Fake {
    fn set<T>(&self, change: impl FnOnce(&mut Script) -> T) -> T {
        change(&mut self.0.lock().unwrap())
    }
}

/// A fonte como a transmissão recebe: some quando ela solta.
struct Lent {
    fake: Fake,
    due: Instant,
}

impl Lent {
    fn new(fake: &Fake) -> Box<Self> {
        Box::new(Self {
            fake: fake.clone(),
            due: Instant::now(),
        })
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        self.fake.set(|s| s.closed += 1);
    }
}

impl Source for Lent {
    fn open(&mut self, _: &Gpu) -> Result<(), VideoError> {
        std::thread::sleep(self.fake.set(|s| s.slow));
        self.fake.set(|s| {
            s.opened += 1;
            s.step = 0;
            s.fail.clone().map_or(Ok(()), Err)
        })
    }

    fn tune(&mut self, max: Size, fps: u32) {
        self.fake.set(|s| {
            s.tuned.push((max, fps));
            s.fps = fps;
        });
    }

    /// Como a tela de verdade: respeita a paciência, e diz `Same` quando ainda não é a vez.
    fn next(&mut self, patience: Duration) -> Result<Next, VideoError> {
        let (quiet, fps) = self.fake.set(|s| {
            s.asked += 1;
            if let Some(e) = &s.fail {
                return Err(e.clone());
            }
            let quiet = match s.pause {
                Some(why) => Some(Next::Paused(why)),
                None if s.still && s.step > 0 => Some(Next::Same),
                None => None,
            };
            Ok((quiet, s.fps.max(1)))
        })?;
        let left = self.due.saturating_duration_since(Instant::now());
        if quiet.is_some() || left > patience {
            std::thread::sleep(patience);
            return Ok(quiet.unwrap_or(Next::Same));
        }
        std::thread::sleep(left);
        self.due = (self.due + Duration::from_secs(1) / fps).max(Instant::now());
        let (step, size) = self.fake.set(|s| {
            s.step += 1;
            (s.step, s.size.unwrap_or(GOOD.max))
        });
        let image = Image::Memory(picture(size, step, bars));
        let time_us = now_us();
        Ok(Next::Frame(Frame { image, time_us }))
    }
}

type Log<T> = Arc<Mutex<Vec<T>>>;

struct Call {
    fake: Fake,
    graphics: Arc<Graphics>,
    broadcast: Broadcast,
    sent: Log<Sent>,
    /// Quantos quadros da boa já foram entregues a quem assiste.
    fed: Cell<usize>,
}

impl Call {
    fn start(fake: Fake, good: Option<LaneSettings>, light: Option<LaneSettings>) -> Self {
        let graphics = Arc::new(Graphics::new());
        let sent: Log<Sent> = Log::default();
        let log = sent.clone();
        let broadcast = Broadcast::start(
            graphics.clone(),
            Lent::new(&fake),
            good,
            light,
            Engine::Auto,
            Some(MINE),
            move |event| log.lock().unwrap().push(event),
        )
        .unwrap();
        Self {
            fake,
            graphics,
            broadcast,
            sent,
            fed: Cell::new(0),
        }
    }

    fn packets(&self, wanted: Lane) -> Vec<Packet> {
        let sent = self.sent.lock().unwrap();
        let packets = sent.iter().filter_map(|event| match event {
            Sent::Packet(lane, packet) if *lane == wanted => Some(packet.clone()),
            _ => None,
        });
        packets.collect()
    }

    fn has(&self, wanted: impl Fn(&Sent) -> bool) -> bool {
        self.sent.lock().unwrap().iter().any(wanted)
    }

    fn mine(&self) -> Vec<Frame> {
        let sent = self.sent.lock().unwrap();
        let mine = sent.iter().filter_map(|event| match event {
            Sent::Preview(frame) => Some(frame.clone()),
            _ => None,
        });
        mine.collect()
    }

    /// Entrega o que saiu desde a última vez, menos o quadro `lost`.
    fn feed(&self, watch: &Watch, lost: u64) {
        for packet in self.packets(Lane::Good).split_off(self.fed.get()) {
            self.fed.set(self.fed.get() + 1);
            if packet.sequence != lost {
                watch.push(packet);
            }
        }
    }
}

/// Espera algo acontecer. Generoso: outros programas podem estar ocupando o PC.
fn until(what: &str, done: impl Fn() -> bool) {
    let began = Instant::now();
    while !done() {
        let patience = Duration::from_secs(30);
        assert!(began.elapsed() < patience, "não aconteceu: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn watch_on(graphics: Arc<Graphics>, engine: Engine) -> (Watch, Log<Seen>) {
    let seen: Log<Seen> = Log::default();
    let log = seen.clone();
    let watch = Watch::start(graphics, engine, Delivery::Memory, move |event| {
        log.lock().unwrap().push(event)
    });
    (watch.unwrap(), seen)
}

fn watch(engine: Engine) -> (Watch, Log<Seen>) {
    watch_on(Arc::new(Graphics::new()), engine)
}

fn frames(seen: &Log<Seen>) -> Vec<Frame> {
    let seen = seen.lock().unwrap();
    let frames = seen.iter().filter_map(|event| match event {
        Seen::Frame(frame) => Some(frame.clone()),
        _ => None,
    });
    frames.collect()
}

fn count(seen: &Log<Seen>, wanted: impl Fn(&Seen) -> bool) -> usize {
    seen.lock().unwrap().iter().filter(|e| wanted(e)).count()
}

fn asked(seen: &Log<Seen>) -> usize {
    count(seen, |e| matches!(e, Seen::NeedKeyframe))
}

#[test]
fn uma_fonte_alimenta_duas_versoes_e_as_duas_chegam() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), Some(LIGHT));
    until("30 quadros na boa", || call.packets(Lane::Good).len() >= 30);
    until("5 na leve", || call.packets(Lane::Light).len() >= 5);
    let (good, light) = (call.packets(Lane::Good), call.packets(Lane::Light));
    println!("{} quadros na boa, {} na leve", good.len(), light.len());
    // Cada uma no seu ritmo, por mais devagar que o PC esteja: a leve nunca passa de 10 por
    // segundo. E a fonte só foi aberta e ajustada uma vez.
    let long = light[light.len() - 1].time_us - light[0].time_us;
    let most = long / 100_000 + 2;
    assert!(light.len() as u64 <= most, "{} em {long} µs", light.len());
    assert!(good.len() > light.len());
    let source = call.fake.set(|s| (s.opened, s.tuned.clone()));
    assert_eq!(source, (1, vec![(GOOD.max, 30)]));
    let mine =
        |e: &Sent| matches!(e, Sent::Preview(f) if f.format() == Format::Nv12 && f.gpu().is_none());
    assert!(call.has(mine));
    for (packets, size) in [(good, GOOD.max), (light, Size::new(852, 480))] {
        let numbers = packets.iter().map(|p| p.sequence);
        assert!(numbers.eq(1..=packets.len() as u64));
        assert!(packets.windows(2).all(|w| w[0].time_us < w[1].time_us));
        let (watch, seen) = watch(Engine::Auto);
        packets.iter().cloned().for_each(|p| watch.push(p));
        until("todos os quadros", || frames(&seen).len() == packets.len());
        let images = frames(&seen);
        let right = |f: &Frame| f.size() == size && f.format() == Format::Nv12 && f.gpu().is_none();
        assert!(images.iter().all(right));
        // A hora da captura atravessa sem mudar.
        let times = images.iter().map(|f| f.time_us);
        assert!(times.eq(packets.iter().map(|p| p.time_us)));
    }
}

#[test]
fn a_imagem_que_chega_e_a_que_saiu() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), None);
    until("começar", || call.packets(Lane::Good).len() >= 10);
    let (watch, seen) = watch(Engine::Auto);
    let packets = call.packets(Lane::Good);
    packets.iter().take(10).cloned().for_each(|p| watch.push(p));
    until("chegar", || frames(&seen).len() == 10);
    let mut compared = 0;
    for event in call.sent.lock().unwrap().iter() {
        let Sent::Preview(mine) = event else { continue };
        if let Some(theirs) = frames(&seen).iter().find(|f| f.time_us == mine.time_us) {
            let (a, b) = (mine.to_memory().unwrap(), theirs.to_memory().unwrap());
            assert!(likeness(&a, &b).unwrap() > 24.0);
            compared += 1;
        }
    }
    assert_eq!(compared, 10);
}

#[test]
fn trocar_a_qualidade_nao_reabre_a_fonte() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), None);
    let (watch, seen) = watch(Engine::Auto);
    until("começar", || call.packets(Lane::Good).len() >= 10);
    assert!(call.packets(Lane::Light).is_empty());
    call.feed(&watch, 0);
    // Só a taxa, depois o tamanho e os quadros, e por fim liga a leve.
    let slower = LaneSettings {
        bitrate: 1_000_000,
        ..GOOD
    };
    call.broadcast.set_lane(Lane::Good, Some(slower));
    std::thread::sleep(Duration::from_millis(400));
    let small = LaneSettings {
        max: Size::new(640, 360),
        fps: 15,
        bitrate: 500_000,
    };
    call.broadcast.set_lane(Lane::Good, Some(small));
    call.broadcast.set_lane(Lane::Light, Some(LIGHT));
    until("o tamanho novo do outro lado", || {
        call.feed(&watch, 0);
        frames(&seen).last().is_some_and(|f| f.size() == small.max)
    });
    until("a leve", || !call.packets(Lane::Light).is_empty());
    assert!(call.packets(Lane::Light)[0].keyframe);
    assert_eq!(call.fake.set(|s| s.opened), 1);
    // Desligada, para de sair.
    call.broadcast.set_lane(Lane::Light, None);
    std::thread::sleep(Duration::from_millis(500));
    let stopped = call.packets(Lane::Light).len();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(call.packets(Lane::Light).len(), stopped);
    let bad = count(&seen, |e| matches!(e, Seen::Trouble(_) | Seen::Rejected(_)));
    assert_eq!(bad, 0);
}

#[test]
fn quem_perde_um_quadro_para_pede_e_volta_no_quadro_chave() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), None);
    until("começar", || call.packets(Lane::Good).len() >= 20);
    // Quem chega no meio não vê nada, e pede.
    call.fed.set(5);
    let (watch, seen) = watch(Engine::Auto);
    call.feed(&watch, 0);
    until("o primeiro pedido", || asked(&seen) == 1);
    std::thread::sleep(Duration::from_millis(300));
    assert!(frames(&seen).is_empty());
    call.broadcast.request_keyframe(Lane::Good);
    until("a imagem", || {
        call.feed(&watch, 0);
        !frames(&seen).is_empty()
    });
    let sent_at = |time: u64| {
        let packets = call.packets(Lane::Good);
        packets.into_iter().find(|p| p.time_us == time).unwrap()
    };
    assert!(sent_at(frames(&seen)[0].time_us).keyframe);

    // Agora some um no caminho.
    let before = asked(&seen);
    let lost = call.fed.get() as u64 + 3;
    until("outro pedido", || {
        call.feed(&watch, lost);
        asked(&seen) > before
    });
    let stopped = frames(&seen).last().unwrap().time_us;
    assert_eq!(sent_at(stopped).sequence, lost - 1, "parou no último bom");
    // Sem resposta, insiste, mas só uma vez por segundo.
    let (began, before) = (Instant::now(), asked(&seen));
    while began.elapsed() < Duration::from_millis(2_500) {
        call.feed(&watch, lost);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!((2..=3).contains(&(asked(&seen) - before)));
    assert_eq!(frames(&seen).last().unwrap().time_us, stopped);
    call.broadcast.request_keyframe(Lane::Good);
    until("a volta", || {
        call.feed(&watch, lost);
        frames(&seen).last().unwrap().time_us > stopped
    });
    let images = frames(&seen);
    let back = images.iter().find(|f| f.time_us > stopped).unwrap();
    assert!(sent_at(back.time_us).keyframe);
}

#[test]
fn trocar_de_versao_usa_a_mesma_janela_e_comeca_no_quadro_chave() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), Some(LIGHT));
    let light = || call.packets(Lane::Light);
    until("começar", || light().len() >= 5);
    let (watch, seen) = watch(Engine::Auto);
    call.feed(&watch, 0);
    until("a boa", || !frames(&seen).is_empty());
    // A leve tem números menores que os da boa, e nem por isso é atrasada.
    let before = asked(&seen);
    watch.restart();
    until("pedir logo", || asked(&seen) == before + 1);
    let start = light();
    start.iter().cloned().for_each(|p| watch.push(p));
    let small = |f: &Frame| f.size() == Size::new(852, 480);
    until("a leve", || {
        frames(&seen).iter().filter(|f| small(f)).count() == start.len()
    });
}

#[test]
fn quadros_fora_de_ordem_nao_travam_a_imagem() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), None);
    until("começar", || call.packets(Lane::Good).len() >= 20);
    let mut packets = call.packets(Lane::Good);
    drop(call);
    let total = packets.len();
    packets[1..]
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .for_each(|three| three.reverse());
    let (watch, seen) = watch(Engine::Auto);
    packets.into_iter().for_each(|p| watch.push(p));
    until("todos", || frames(&seen).len() == total);
    let images = frames(&seen);
    assert!(images.windows(2).all(|w| w[0].time_us < w[1].time_us));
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

#[test]
fn lixo_da_rede_nao_derruba_e_a_imagem_volta() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), None);
    until("começar", || call.packets(Lane::Good).len() >= 30);
    let clean = call.packets(Lane::Good);
    drop(call);
    for engine in [Engine::Auto, Engine::Processor] {
        let mut random = noise(77);
        let (watch, seen) = watch(engine);
        let mut sequence = 0;
        let mut push = |data: Vec<u8>, keyframe: bool| {
            sequence += 1;
            // Horas absurdas também não podem fazer nada.
            let time_us = [u64::MAX - sequence, 0, sequence * 33_333][sequence as usize % 3];
            watch.push(Packet {
                data,
                keyframe,
                time_us,
                sequence,
            });
            std::thread::sleep(Duration::from_millis(17));
        };
        for round in 0..150 {
            let mut data = clean[round % clean.len()].data.clone();
            match round % 5 {
                0 => data.truncate(random() % data.len()),
                1 => data = (0..random() % 4_000).map(|_| random() as u8).collect(),
                2 => {
                    // Um começo de verdade com um byte trocado.
                    data = clean[0].data.clone();
                    data[4 + random() % 40] = random() as u8;
                }
                3 => {
                    data = [0, 0, 0, 1, 0x65].into();
                    data.extend((0..random() % 4_000).map(|_| random() as u8));
                }
                _ => {}
            }
            push(data, random().is_multiple_of(2));
        }
        push(vec![0; 3 << 20], true);
        let huge = |e: &Seen| matches!(e, Seen::Rejected(Reject::TooManyBytes));
        until("recusar o grande demais", || count(&seen, huge) == 1);
        let before = frames(&seen).len();
        for packet in &clean {
            push(packet.data.clone(), packet.keyframe);
        }
        until("a imagem voltar", || {
            frames(&seen).len() >= before + clean.len()
        });
        let refused = count(&seen, |e| matches!(e, Seen::Rejected(_)));
        let trouble = count(&seen, |e| matches!(e, Seen::Trouble(_)));
        println!("{engine:?}: {refused} recusados, {trouble} problemas, {before} imagens no meio");
        assert!(refused > 30);
    }
}

#[test]
fn tela_parada_repete_uma_vez_por_segundo_e_atende_quem_chega() {
    let _turn = alone();
    let fake = Fake::default();
    fake.set(|s| s.still = true);
    let call = Call::start(fake, Some(GOOD), None);
    let keys = || {
        let packets = call.packets(Lane::Good);
        packets.iter().filter(|p| p.keyframe).count()
    };
    until("o primeiro", || !call.packets(Lane::Good).is_empty());
    std::thread::sleep(Duration::from_millis(3_300));
    let sent = call.packets(Lane::Good).len();
    assert!((3..=5).contains(&sent), "{sent} quadros em 3 s parados");
    call.broadcast.request_keyframe(Lane::Good);
    let began = Instant::now();
    until("o quadro-chave", || keys() == 2);
    println!("quadro-chave {:?} depois do pedido", began.elapsed());
    // Dez pessoas pedindo juntas não viram dez quadros-chave.
    for _ in 0..10 {
        call.broadcast.request_keyframe(Lane::Good);
        std::thread::sleep(Duration::from_millis(30));
    }
    std::thread::sleep(Duration::from_millis(700));
    assert!((3..=4).contains(&keys()), "{}", keys());
}

#[test]
fn a_placa_se_perde_e_a_transmissao_volta() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), None);
    until("começar", || call.packets(Lane::Good).len() >= 5);
    call.graphics.current().unwrap().pretend_lost();
    until("voltar", || call.has(|e| matches!(e, Sent::GpuBack)));
    let packets = |back: bool| {
        let sent = call.sent.lock().unwrap();
        let lost = sent
            .iter()
            .position(|e| matches!(e, Sent::GpuBack))
            .unwrap();
        let part = if back { &sent[lost..] } else { &sent[..lost] };
        let packets = part.iter().filter_map(|e| match e {
            Sent::Packet(_, packet) => Some(packet.clone()),
            _ => None,
        });
        packets.collect::<Vec<_>>()
    };
    until("mandar de novo", || packets(true).len() >= 10);
    let (before, after) = (packets(false), packets(true));
    assert!(after[0].keyframe, "recomeça por um quadro-chave");
    assert_eq!(after[0].sequence, before.last().unwrap().sequence + 1);
    assert_eq!(call.fake.set(|s| s.opened), 2);
    assert!(call.has(|e| matches!(e, Sent::GpuLost)));
    assert!(!call.has(|e| matches!(e, Sent::Ended(_))));
}

#[test]
fn quem_assiste_tambem_volta_depois_de_a_placa_se_perder() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), None);
    let graphics = Arc::new(Graphics::new());
    let old = graphics.current().unwrap();
    if !old.is_hardware() {
        return;
    }
    let (watch, seen) = watch_on(graphics.clone(), Engine::Auto);
    until("a imagem", || {
        call.feed(&watch, 0);
        !frames(&seen).is_empty()
    });
    old.pretend_lost();
    until("perceber", || {
        call.feed(&watch, 0);
        count(&seen, |e| matches!(e, Seen::Trouble(VideoError::GpuLost))) == 1
    });
    let before = frames(&seen).len();
    call.broadcast.request_keyframe(Lane::Good);
    until("voltar", || {
        call.feed(&watch, 0);
        frames(&seen).len() > before
    });
    assert_ne!(graphics.current().unwrap(), old);
}

#[test]
fn redimensionar_a_janela_nao_reabre_a_cada_passo() {
    let _turn = alone();
    let fake = Fake::default();
    fake.set(|s| s.size = Some(Size::new(800, 600)));
    let call = Call::start(fake, Some(GOOD), None);
    until("começar", || call.packets(Lane::Good).len() >= 5);
    for i in 0..40 {
        call.fake
            .set(|s| s.size = Some(Size::new(800 + i * 8, 600)));
        std::thread::sleep(Duration::from_millis(25));
    }
    let sizes = || -> Vec<Size> {
        let packets = call.packets(Lane::Good);
        let sizes = packets.iter().map(|p| h264::inspect(&p.data).unwrap().size);
        sizes.flatten().collect()
    };
    let last = Size::new(1112, 600);
    until("o tamanho final", || sizes().last() == Some(&last));
    println!("tamanhos por onde o vídeo passou: {:?}", sizes());
    assert!(sizes().len() <= 4);
}

#[test]
fn a_fonte_para_volta_e_acaba_com_aviso() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), None);
    until("começar", || call.packets(Lane::Good).len() >= 5);
    call.fake.set(|s| s.pause = Some(Pause::Minimized));
    let paused = |e: &Sent| matches!(e, Sent::Paused(Pause::Minimized));
    until("avisar que parou", || call.has(paused));
    call.fake.set(|s| s.pause = None);
    until("avisar que voltou", || {
        call.has(|e| matches!(e, Sent::Resumed))
    });
    call.fake.set(|s| s.fail = Some(VideoError::WindowClosed));
    let ended = |e: &Sent| matches!(e, Sent::Ended(VideoError::WindowClosed));
    until("acabar", || call.has(ended));
}

#[test]
fn a_fonte_que_nao_abre_diz_por_que() {
    let _turn = alone();
    let fake = Fake::default();
    fake.set(|s| s.fail = Some(VideoError::CameraBusy));
    let call = Call::start(fake, Some(GOOD), None);
    until("dizer", || {
        call.has(|e| matches!(e, Sent::Ended(VideoError::CameraBusy)))
    });
    // Já solta: dá pra tentar de novo na mesma hora.
    assert_eq!(call.fake.set(|s| s.closed), 1);
    assert_eq!(
        call.sent.lock().unwrap().len(),
        1,
        "nem Opened, nem mais nada"
    );
}

/// O maior tempo entre um quadro e o seguinte, em ms.
fn longest(times: impl Iterator<Item = u64>) -> u64 {
    let times: Vec<u64> = times.collect();
    let gaps = times.windows(2).map(|w| (w[1] - w[0]) / 1_000);
    gaps.max().unwrap_or(u64::MAX)
}

/// Abrir um compressor leva até meio segundo, e quem já assiste não tem nada com isso.
#[test]
fn quem_ja_assiste_nao_congela_quando_chega_mais_gente() {
    let _turn = alone();
    for step in 0..6 {
        picture(GOOD.max, step, bars);
    }
    let call = Call::start(Fake::default(), Some(GOOD), None);
    until("a boa", || call.packets(Lane::Good).len() >= 15);
    for times in 1..=3 {
        call.broadcast.set_lane(Lane::Light, Some(LIGHT));
        until("a leve", || call.packets(Lane::Light).len() >= times * 4);
        call.broadcast.set_lane(Lane::Light, None);
        let good = call.packets(Lane::Good).len();
        until("seguir", || call.packets(Lane::Good).len() >= good + 5);
    }
    // Trocar a qualidade da boa também não a cala: a de antes segue até a nova abrir.
    let small = LaneSettings {
        max: Size::new(640, 360),
        ..GOOD
    };
    let before = call.packets(Lane::Good).len();
    call.broadcast.set_lane(Lane::Good, Some(small));
    until("trocar", || {
        call.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    Sent::Engine {
                        lane: Lane::Good,
                        ..
                    }
                )
            })
            .count()
            == 2
    });
    until("seguir", || call.packets(Lane::Good).len() >= before + 20);
    let good = call.packets(Lane::Good);
    let gap = longest(good.iter().map(|p| p.time_us));
    assert!(gap < 250, "congelou por {gap} ms");
}

#[test]
fn eu_me_vejo_igual_com_ou_sem_alguem_assistindo() {
    let _turn = alone();
    // Gerar as imagens no meio da medida contaria como atraso da transmissão.
    for step in 0..6 {
        picture(GOOD.max, step, bars);
    }
    let call = Call::start(Fake::default(), None, None);
    until("me ver sozinho", || call.mine().len() >= 10);
    assert!(matches!(call.sent.lock().unwrap()[0], Sent::Opened));
    // Vai chegando gente, na boa e na leve, em tamanhos diferentes do meu.
    let small = LaneSettings {
        max: Size::new(640, 360),
        ..GOOD
    };
    call.broadcast.set_lane(Lane::Light, Some(LIGHT));
    until("a leve", || call.packets(Lane::Light).len() >= 5);
    call.broadcast.set_lane(Lane::Good, Some(small));
    until("a boa", || call.packets(Lane::Good).len() >= 20);
    call.broadcast.set_lane(Lane::Good, None);
    call.broadcast.set_lane(Lane::Light, None);
    let before = call.mine().len();
    until("continuar me vendo", || call.mine().len() >= before + 10);
    let mine = call.mine();
    assert!(mine
        .iter()
        .all(|f| f.size() == MINE.max && f.gpu().is_none()));
    assert!(mine.windows(2).all(|w| w[0].time_us < w[1].time_us));
    // Os quadros da fonte vêm a 30 por segundo, e nenhuma versão ligada atrasa os meus.
    let long = mine[mine.len() - 1].time_us - mine[0].time_us;
    let rate = mine.len() as u64 * 1_000_000 / long;
    assert!((20..=31).contains(&rate), "{rate} por segundo");
    let gap = longest(mine.iter().map(|f| f.time_us));
    assert!(gap < 250, "congelou por {gap} ms");

    // Menor, porque a janela encolheu. E depois, não quero mais me ver.
    let tiny = Preview {
        max: Size::new(320, 180),
        ..MINE
    };
    call.broadcast.set_preview(Some(tiny));
    until("encolher", || {
        call.mine().last().is_some_and(|f| f.size() == tiny.max)
    });
    call.broadcast.set_preview(None);
    std::thread::sleep(Duration::from_millis(300));
    let stopped = call.mine().len();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(call.mine().len(), stopped);
}

#[test]
fn placa_que_se_perde_sempre_acaba_com_aviso() {
    let _turn = alone();
    let fake = Fake::default();
    let call = Call::start(fake, Some(GOOD), None);
    until("começar", || call.packets(Lane::Good).len() >= 5);
    call.fake.set(|s| s.fail = Some(VideoError::GpuLost));
    until("desistir", || {
        call.has(|e| matches!(e, Sent::Ended(VideoError::GpuLost)))
    });
    let sent = call.sent.lock().unwrap();
    let lost = sent.iter().filter(|e| matches!(e, Sent::GpuLost)).count();
    let back = sent.iter().filter(|e| matches!(e, Sent::GpuBack)).count();
    // Um aviso só, e nenhum de que voltou: ela nunca voltou.
    assert_eq!((lost, back), (1, 0));
}

#[test]
fn quem_assiste_passa_pro_processador_se_a_placa_nao_para_de_pe() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), None);
    let graphics = Arc::new(Graphics::new());
    if !graphics.current().unwrap().is_hardware() {
        return;
    }
    let (watch, seen) = watch_on(graphics.clone(), Engine::Auto);
    let lost = || count(&seen, |e| matches!(e, Seen::Trouble(VideoError::GpuLost)));
    for time in 1..=3 {
        let before = frames(&seen).len();
        call.broadcast.request_keyframe(Lane::Good);
        until("a imagem", || {
            call.feed(&watch, 0);
            frames(&seen).len() > before
        });
        graphics.current().unwrap().pretend_lost();
        until("perceber", || {
            call.feed(&watch, 0);
            lost() == time
        });
    }
    call.broadcast.request_keyframe(Lane::Good);
    until("o processador", || {
        call.feed(&watch, 0);
        count(&seen, |e| matches!(e, Seen::Engine { on_card: false })) == 1
    });
}

#[test]
fn pedidos_de_quadro_chave_nao_passam_dos_60_por_segundo() {
    let _turn = alone();
    let fast = LaneSettings {
        max: Size::new(640, 360),
        fps: 60,
        bitrate: 1_500_000,
    };
    let fake = Fake::default();
    fake.set(|s| s.size = Some(fast.max));
    let call = Call::start(fake, Some(fast), None);
    until("começar", || call.packets(Lane::Good).len() >= 60);
    let (began, before) = (now_us(), call.packets(Lane::Good).len());
    for i in 0..10 {
        call.broadcast.request_keyframe(Lane::Good);
        std::thread::sleep(Duration::from_millis(1_003 + i));
    }
    let packets = call.packets(Lane::Good).split_off(before);
    let long = (now_us() - began) as f64 / 1e6;
    let keys = packets.iter().filter(|p| p.keyframe).count();
    let rate = packets.len() as f64 / long;
    println!("{rate:.2} por segundo, com {keys} quadros-chave pedidos");
    assert!(keys >= 9);
    // Dois podem ter saído juntos nas pontas da medida.
    assert!(packets.len() as f64 <= long * 60.0 + 2.0, "{rate:.2}");
}

#[test]
fn contagem_que_recomeca_sem_aviso_nao_congela() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), None);
    until("começar", || call.packets(Lane::Good).len() >= 40);
    let packets = call.packets(Lane::Good);
    drop(call);
    let (watch, seen) = watch(Engine::Auto);
    packets.iter().cloned().for_each(|p| watch.push(p));
    until("todos", || frames(&seen).len() == packets.len());
    let before = asked(&seen);
    // Quem manda caiu e voltou, e ninguém chamou `restart`.
    for packet in packets.iter().take(20).cloned() {
        watch.push(packet);
        std::thread::sleep(Duration::from_millis(20));
    }
    until("pedir", || asked(&seen) > before);
    for (packet, sequence) in packets.iter().cloned().zip(21..) {
        watch.push(Packet { sequence, ..packet });
    }
    until("a imagem voltar", || {
        frames(&seen).len() == packets.len() * 2
    });
}

#[test]
fn depois_de_trocar_ou_soltar_nao_sai_quadro_antigo() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), None);
    until("começar", || call.packets(Lane::Good).len() >= 40);
    let packets = call.packets(Lane::Good);
    drop(call);
    for stop in [false, true] {
        let (watch, seen) = watch(Engine::Processor);
        packets.iter().cloned().for_each(|p| watch.push(p));
        until("a imagem", || !frames(&seen).is_empty());
        if stop {
            drop(watch);
        } else {
            watch.restart();
        }
        let shown = frames(&seen).len();
        std::thread::sleep(Duration::from_millis(700));
        // Só o que já estava saindo naquele instante.
        let late = frames(&seen).len() - shown;
        assert!(late <= usize::from(!stop), "{late} quadros antigos");
        assert!(shown < packets.len());
    }
}

/// Uma câmera que abre e demora pra dar a primeira imagem não pode ocupar um núcleo inteiro.
#[test]
fn esperar_a_primeira_imagem_nao_gasta_processador() {
    let _turn = alone();
    let fake = Fake::default();
    fake.set(|s| s.pause = Some(Pause::Minimized));
    let call = Call::start(fake, Some(GOOD), None);
    until("abrir", || call.has(|e| matches!(e, Sent::Opened)));
    let before = call.fake.set(|s| s.asked);
    std::thread::sleep(Duration::from_secs(1));
    let asked = call.fake.set(|s| s.asked) - before;
    assert!(asked < 100, "{asked} perguntas em 1 s");
}

#[test]
fn soltar_dentro_do_aviso_nao_trava() {
    let _turn = alone();
    let (tell, done) = mpsc::channel();
    let patience = Duration::from_secs(20);

    let slot: Arc<Mutex<Option<Broadcast>>> = Arc::default();
    let (theirs, told) = (slot.clone(), tell.clone());
    let on_event = move |_| {
        let mine = theirs.lock().unwrap().take();
        if mine.is_some() {
            drop(mine);
            let _ = told.send(());
        }
    };
    let fake = Fake::default();
    let graphics = Arc::new(Graphics::new());
    let engine = Engine::Auto;
    let source = Lent::new(&fake);
    let made = Broadcast::start(graphics, source, Some(GOOD), None, engine, None, on_event);
    *slot.lock().unwrap() = Some(made.unwrap());
    done.recv_timeout(patience)
        .expect("a transmissão espera por ela mesma");
    until("a fonte ser solta", || fake.set(|s| s.closed) == 1);

    let slot: Arc<Mutex<Option<Watch>>> = Arc::default();
    let theirs = slot.clone();
    let on_event = move |_| {
        let mine = theirs.lock().unwrap().take();
        if mine.is_some() {
            drop(mine);
            let _ = tell.send(());
        }
    };
    let graphics = Arc::new(Graphics::new());
    let made = Watch::start(graphics, Engine::Processor, Delivery::Memory, on_event);
    *slot.lock().unwrap() = Some(made.unwrap());
    done.recv_timeout(patience)
        .expect("quem assiste espera por ele mesmo");
}

#[test]
fn soltar_desliga_rapido_e_solta_a_fonte() {
    let _turn = alone();
    let call = Call::start(Fake::default(), Some(GOOD), Some(LIGHT));
    let (watch, seen) = watch(Engine::Auto);
    until("a imagem", || {
        call.feed(&watch, 0);
        !frames(&seen).is_empty()
    });
    let (fake, sent) = (call.fake.clone(), call.sent.clone());
    let began = Instant::now();
    drop(call);
    drop(watch);
    println!("tudo desligado em {:?}", began.elapsed());
    assert!(began.elapsed() < Duration::from_millis(3_500));
    let count = (sent.lock().unwrap().len(), seen.lock().unwrap().len());
    until("a fonte ser solta", || fake.set(|s| s.closed) == 1);
    std::thread::sleep(Duration::from_millis(300));
    let after = (sent.lock().unwrap().len(), seen.lock().unwrap().len());
    assert_eq!(count, after, "saiu aviso depois de soltar");
}

/// Uma câmera que demora: ninguém fica preso esperando ela, nem pra ligar nem pra desligar.
#[test]
fn fonte_presa_no_windows_nao_prende_ninguem() {
    let _turn = alone();
    let fake = Fake::default();
    fake.set(|s| s.slow = Duration::from_secs(4));
    let began = Instant::now();
    let call = Call::start(fake.clone(), Some(GOOD), None);
    let started = began.elapsed();
    assert!(started < Duration::from_secs(1), "ligar levou {started:?}");
    std::thread::sleep(Duration::from_millis(500));
    let sent = call.sent.clone();
    let began = Instant::now();
    drop(call);
    let took = began.elapsed();
    assert!(took < Duration::from_secs(3), "soltar levou {took:?}");
    assert_eq!(fake.set(|s| s.closed), 0, "ainda presa");
    until("ser solta assim que o Windows devolver", || {
        fake.set(|s| s.closed) == 1
    });
    std::thread::sleep(Duration::from_millis(200));
    assert!(sent.lock().unwrap().is_empty(), "avisou depois de soltar");
}
