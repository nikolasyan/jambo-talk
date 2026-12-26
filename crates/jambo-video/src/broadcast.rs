//! Quem manda: uma fonte, até duas compressões ao mesmo tempo, e os bytes saindo.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, PoisonError,
    },
    time::{Duration, Instant},
};

use crate::{
    alone::Alone,
    clock::now_us,
    convert::Converter,
    encode::{Encoded, Encoder, EncoderSettings, Engine},
    error::{Result, VideoError},
    frame::{Delivery, Download, Frame},
    gate::Packet,
    gpu::{Gpu, Graphics},
    pace::{Budget, Pace, RateCheck},
    pixels::Format,
    size::Size,
    source::{Next, Pause, Source},
};

/// Qual das duas versões da mesma imagem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lane {
    /// Na qualidade escolhida.
    Good,
    /// Pra quem está com a internet fraca ou passa pelo intermediário.
    Light,
}

pub const LANES: [Lane; 2] = [Lane::Good, Lane::Light];

/// A qualidade de uma versão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneSettings {
    /// O maior tamanho. Uma imagem menor não é esticada.
    pub max: Size,
    /// Até 60.
    pub fps: u32,
    /// Bits por segundo.
    pub bitrate: u32,
}

/// Como a pessoa se vê. Não depende das versões: funciona até sem ninguém assistindo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preview {
    /// O maior tamanho. Pedir só o que aparece na tela sai mais barato.
    pub max: Size,
    /// Até 60.
    pub fps: u32,
    pub delivery: Delivery,
}

/// O que sai da thread de quem comprime.
#[derive(Debug)]
pub enum Sent {
    /// A fonte abriu. É o primeiro aviso, se não for direto o `Ended`.
    Opened,
    /// Um quadro pronto pra rede.
    Packet(Lane, Packet),
    /// A própria imagem, em NV12, pra pessoa se ver. Só vem se foi pedida, e sempre no mesmo
    /// tamanho enquanto a fonte e o pedido não mudarem.
    Preview(Frame),
    /// A fonte parou por um motivo que passa. Quem assiste fica no último quadro.
    Paused(Pause),
    /// Voltou.
    Resumed,
    /// Quem está comprimindo esta versão: pela placa ou pelo processador.
    Engine {
        lane: Lane,
        on_card: bool,
        name: String,
    },
    /// A placa de vídeo se perdeu. Já está tentando voltar.
    GpuLost,
    /// Voltou, em outro dispositivo. Os quadros de antes não valem mais.
    GpuBack,
    /// Acabou, ou nem abriu, por este motivo. É o último aviso, e a fonte já foi solta.
    Ended(VideoError),
}

/// Tela parada: repete o último quadro uma vez por segundo. Quem recebe sabe que está vivo, e
/// a imagem vai ficando mais nítida.
const REPEAT_US: u64 = 1_000_000;

/// Com um compressor abrindo, de quanto em quanto tempo ver se ficou pronto.
const OPENING_US: u64 = 10_000;

/// Dois quadros-chave não saem mais juntos que isto, mesmo com muita gente pedindo.
const KEY_GAP_US: u64 = 500_000;

/// Enquanto a pessoa arrasta a borda da janela, o tamanho do vídeo não muda.
const SETTLE_US: u64 = 300_000;

/// O maior tempo entre uma olhada e outra nos pedidos que chegaram.
const TICK: Duration = Duration::from_millis(15);

/// Com a fonte andando, um pedido de quadro-chave espera o próximo quadro por até isto, em vez
/// de repetir o último e mandar um a mais.
const KEY_WAIT_US: u64 = 100_000;

/// Funcionando há este tempo, a placa perdida é um caso novo, e as tentativas recomeçam.
const STEADY: Duration = Duration::from_secs(5);

/// Pausas antes de cada tentativa de voltar depois de a placa se perder. Acabaram, acabou.
const COMEBACK: [Duration; 6] = [
    Duration::from_millis(100),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(3),
    Duration::from_secs(5),
];

/// Uma transmissão ligada. Soltar desliga a fonte e as compressões: nenhum aviso começa depois.
/// Pode soltar de dentro de um aviso, e soltar nunca prende por mais de 1,5 s: uma câmera presa
/// dentro do Windows é solta assim que ele devolver.
pub struct Broadcast {
    shared: Arc<Shared>,
    thread: Alone,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    orders: Mutex<Orders>,
}

#[derive(Default, Clone, Copy)]
struct Orders {
    settings: [Option<LaneSettings>; 2],
    preview: Option<Preview>,
    keyframe: [bool; 2],
}

impl Shared {
    fn change<T>(&self, change: impl FnOnce(&mut Orders) -> T) -> T {
        change(&mut self.orders.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Descansa por `pause`, ou até pedirem pra parar.
    fn rest(&self, pause: Duration) {
        let until = Instant::now() + pause;
        while !self.stopping() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            std::thread::park_timeout(left);
        }
    }
}

impl Broadcast {
    /// Começa a abrir a fonte, e volta já: uma câmera pode demorar segundos. O resultado vem
    /// num aviso, `Sent::Opened` ou `Sent::Ended`. `preview` diz como a pessoa quer se ver, ou
    /// `None` pra não gastar com isso. `on_event` roda na thread da compressão: não pode demorar.
    pub fn start(
        graphics: Arc<Graphics>,
        source: Box<dyn Source>,
        good: Option<LaneSettings>,
        light: Option<LaneSettings>,
        engine: Engine,
        preview: Option<Preview>,
        mut on_event: impl FnMut(Sent) + Send + 'static,
    ) -> Result<Self> {
        let shared = Arc::new(Shared::default());
        shared.change(|orders| {
            orders.settings = [good, light];
            orders.preview = preview;
        });
        let theirs = shared.clone();
        let thread = Alone::start("video-envio", "começar a transmissão", move || {
            let stop = theirs.clone();
            let mut tell = move |event| {
                if !stop.stopping() {
                    on_event(event);
                }
            };
            let mut worker = Worker {
                graphics,
                source,
                shared: theirs,
                lanes: LANES.map(|lane| LaneWorker::new(lane, engine)),
                mirror: Mirror::default(),
                latest: None,
                paused: None,
                source_fps: 0,
                tries: 0,
                lost: false,
                good_since: None,
                on_event: &mut tell,
            };
            let end = worker.run();
            // Só avisa com a fonte solta: quem quiser já pode abrir a mesma câmera.
            drop(worker);
            if let Err(e) = end {
                tracing::warn!("a transmissão acabou: {e}");
                tell(Sent::Ended(e));
            }
        })?;
        Ok(Self { shared, thread })
    }

    /// Troca a qualidade de uma versão, liga ou desliga (`None`) ela. A fonte continua aberta.
    pub fn set_lane(&self, lane: Lane, settings: Option<LaneSettings>) {
        self.shared
            .change(|orders| orders.settings[lane as usize] = settings);
    }

    /// Muda como a pessoa se vê, ou para de mostrar (`None`). Não mexe no que os outros veem.
    pub fn set_preview(&self, preview: Option<Preview>) {
        self.shared.change(|orders| orders.preview = preview);
    }

    /// Alguém precisa de um quadro-chave. Pedidos juntos viram um só.
    pub fn request_keyframe(&self, lane: Lane) {
        self.shared
            .change(|orders| orders.keyframe[lane as usize] = true);
    }
}

impl Drop for Broadcast {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.thread.finish();
    }
}

struct Worker<'a> {
    graphics: Arc<Graphics>,
    source: Box<dyn Source>,
    shared: Arc<Shared>,
    lanes: [LaneWorker; 2],
    mirror: Mirror,
    latest: Option<Frame>,
    paused: Option<Pause>,
    source_fps: u32,
    /// Quantas vezes já tentou voltar, sem dar certo por `STEADY` no meio.
    tries: usize,
    /// Já avisou que a placa se perdeu, e ainda não que voltou.
    lost: bool,
    /// Desde quando tudo funciona nesta placa.
    good_since: Option<Instant>,
    on_event: &'a mut dyn FnMut(Sent),
}

impl Worker<'_> {
    fn open(&mut self) -> Result<Gpu> {
        let gpu = self.graphics.current()?;
        self.source.open(&gpu)?;
        Ok(gpu)
    }

    /// `Ok` quando pediram pra parar.
    fn run(&mut self) -> Result<()> {
        self.tune_source();
        let mut gpu = self.open();
        let mut opened = false;
        while !self.shared.stopping() {
            if gpu.is_ok() && !opened {
                opened = true;
                (self.on_event)(Sent::Opened);
            }
            let turned = gpu
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|gpu| self.turn(gpu));
            let Err(e) = turned else {
                continue;
            };
            if e != VideoError::GpuLost {
                return Err(e);
            }
            if opened && !std::mem::replace(&mut self.lost, true) {
                tracing::warn!("a placa de vídeo se perdeu; reabrindo");
                (self.on_event)(Sent::GpuLost);
            }
            self.latest = None;
            self.lanes.iter_mut().for_each(LaneWorker::forget_gpu);
            self.mirror.forget_gpu();
            match self.come_back()? {
                Some(new) => gpu = Ok(new),
                None => return Ok(()),
            }
        }
        Ok(())
    }

    /// `None` se pediram pra parar no meio.
    fn come_back(&mut self) -> Result<Option<Gpu>> {
        if self
            .good_since
            .take()
            .is_some_and(|at| at.elapsed() >= STEADY)
        {
            self.tries = 0;
        }
        let mut last = VideoError::GpuLost;
        while let Some(pause) = COMEBACK.get(self.tries) {
            self.tries += 1;
            self.shared.rest(*pause);
            if self.shared.stopping() {
                return Ok(None);
            }
            match self.open() {
                Ok(gpu) => return Ok(Some(gpu)),
                // A janela fechou enquanto isso: não adianta insistir.
                Err(e @ (VideoError::WindowClosed | VideoError::MonitorGone)) => return Err(e),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Uma volta: vê os pedidos, espera a fonte um pouco e manda o que estiver na hora.
    fn turn(&mut self, gpu: &Gpu) -> Result<()> {
        gpu.check()?;
        self.tune_source();
        let now = now_us();
        let lanes = self.lanes.iter().filter_map(|lane| lane.due_in(now));
        let due = lanes.chain(self.mirror.due_in(now));
        // Sem a primeira imagem ninguém tem o que mandar, e uma câmera pode demorar pra dar ela.
        let patience = due
            .filter(|_| self.latest.is_some())
            .map(Duration::from_micros)
            .fold(TICK, Duration::min);
        let next = self.source.next(patience)?;
        // Só agora: abrir uma placa quebrada também dá certo, usar ela é que não.
        if std::mem::take(&mut self.lost) {
            (self.on_event)(Sent::GpuBack);
        }
        match next {
            Next::Frame(frame) => {
                self.latest = Some(frame);
                self.lanes.iter_mut().for_each(|lane| lane.fresh = true);
                self.mirror.fresh = true;
                if self.paused.take().is_some() {
                    (self.on_event)(Sent::Resumed);
                }
            }
            Next::Same => {}
            Next::Paused(why) => {
                if self.paused.replace(why) != Some(why) {
                    (self.on_event)(Sent::Paused(why));
                }
            }
        }
        let Some(latest) = &self.latest else {
            return Ok(());
        };
        for lane in &mut self.lanes {
            lane.work(gpu, latest, self.on_event)?;
        }
        if let Some(mine) = self.mirror.work(gpu, latest)? {
            (self.on_event)(Sent::Preview(mine));
        }
        // Só conta como boa a volta inteira: uma placa quebrada pode falhar só na compressão.
        self.good_since.get_or_insert_with(Instant::now);
        Ok(())
    }

    /// Passa os pedidos adiante, e pra fonte o maior que alguém quer.
    fn tune_source(&mut self) {
        let mut orders = self.shared.change(|orders| {
            let now = *orders;
            orders.keyframe = [false; 2];
            now
        });
        // Quem recebe corta a conexão de quem passa do combinado.
        let fps = |fps: u32| fps.clamp(1, Budget::MAX_FPS);
        for settings in orders.settings.iter_mut().flatten() {
            settings.fps = fps(settings.fps);
        }
        if let Some(preview) = &mut orders.preview {
            preview.fps = fps(preview.fps);
        }
        let mut changed = self.mirror.set(orders.preview);
        for (i, lane) in self.lanes.iter_mut().enumerate() {
            lane.key_wanted |= orders.keyframe[i];
            changed |= lane.settings != orders.settings[i];
            lane.set(orders.settings[i]);
        }
        let lanes = orders.settings.iter().flatten().map(|s| (s.max, s.fps));
        let mine = orders.preview.map(|p| (p.max, p.fps));
        let wanted: Vec<(Size, u32)> = lanes.chain(mine).collect();
        let area = |size: &Size| u64::from(size.width) * u64::from(size.height);
        if let (true, Some(max), Some(fps)) = (
            changed,
            wanted.iter().map(|w| w.0).max_by_key(area),
            wanted.iter().map(|w| w.1).max(),
        ) {
            self.source_fps = fps;
            self.source.tune(max, fps);
        }
        for lane in &mut self.lanes {
            // Com a fonte já no ritmo desta versão, limitar duas vezes só perderia quadros.
            lane.paced = lane.settings.is_some_and(|s| s.fps < self.source_fps);
        }
        self.mirror.paced = orders.preview.is_some_and(|p| p.fps < self.source_fps);
    }
}

/// A pessoa se vendo: converte à parte, porque as versões ligam, desligam e mudam de tamanho.
#[derive(Default)]
struct Mirror {
    settings: Option<Preview>,
    converter: Option<Converter>,
    download: Download,
    pace: Pace,
    paced: bool,
    fresh: bool,
    failures: u32,
}

impl Mirror {
    /// Devolve se mudou.
    fn set(&mut self, settings: Option<Preview>) -> bool {
        if self.settings == settings {
            return false;
        }
        self.settings = settings;
        match settings {
            Some(new) => {
                self.pace.set_fps(new.fps);
                self.fresh = true;
            }
            None => self.forget_gpu(),
        }
        true
    }

    fn forget_gpu(&mut self) {
        self.converter = None;
        self.download = Download::default();
    }

    fn due_in(&self, now: u64) -> Option<u64> {
        (self.settings.is_some() && self.fresh && self.paced).then(|| self.pace.wait(now))
    }

    fn work(&mut self, gpu: &Gpu, latest: &Frame) -> Result<Option<Frame>> {
        let now = now_us();
        let Some(settings) = self.settings.filter(|_| self.fresh) else {
            return Ok(None);
        };
        if self.paced && self.pace.wait(now) > 0 {
            return Ok(None);
        }
        self.fresh = false;
        self.pace.sent(now);
        match self.show(gpu, latest, settings) {
            Ok(frame) => {
                self.failures = 0;
                Ok(Some(frame))
            }
            Err(e) => {
                self.failures += 1;
                self.forget_gpu();
                // Uma vez pode ser azar, e o próximo quadro já vem. Sempre, a pessoa ficaria
                // sem se ver e sem saber por quê.
                if e == VideoError::GpuLost || self.failures > 3 {
                    return Err(e);
                }
                tracing::warn!("a própria imagem falhou: {e}");
                Ok(None)
            }
        }
    }

    fn show(&mut self, gpu: &Gpu, latest: &Frame, settings: Preview) -> Result<Frame> {
        let converter = self
            .converter
            .get_or_insert_with(|| Converter::new(Some(gpu)));
        let size = latest.size().canvas(settings.max);
        let frame = converter.convert(latest, size, Format::Nv12)?;
        settings.delivery.apply(frame, &mut self.download)
    }
}

/// Uma das versões: converte, comprime e numera.
struct LaneWorker {
    lane: Lane,
    settings: Option<LaneSettings>,
    engine: Engine,
    converter: Option<Converter>,
    encoder: Option<Encoder>,
    /// O próximo compressor, abrindo ao lado. Até lá o de antes continua.
    opening: Option<Opening>,
    /// O de agora não serve mais, mesmo com o tamanho e a taxa certos.
    worn: bool,
    /// O tamanho do vídeo que se quer agora.
    target: Option<Size>,
    pace: Pace,
    paced: bool,
    budget: Budget,
    /// Tem um quadro que esta versão ainda não mandou.
    fresh: bool,
    key_wanted: bool,
    /// A qualidade mudou: o tamanho novo vale já.
    hurry: bool,
    /// O tamanho que a imagem passou a ter, e desde quando.
    settling: Option<(Size, u64)>,
    sequence: u64,
    last_sent: u64,
    last_key: u64,
    last_time: u64,
    failures: u32,
    /// Conferindo a última troca de taxa.
    checking: Option<RateCheck>,
    /// Este compressor diz que troca a taxa, mas não troca.
    stubborn: bool,
}

/// Um compressor abrindo em outra thread. Se ninguém mais o quiser, ela mesma o solta.
struct Opening(mpsc::Receiver<Result<Encoder>>);

impl Opening {
    fn start(gpu: &Gpu, settings: EncoderSettings, engine: Engine) -> Result<Self> {
        let (send, receive) = mpsc::channel();
        let gpu = gpu.clone();
        std::thread::Builder::new()
            .name("abre-compressor".into())
            .spawn(move || {
                let _ = send.send(Encoder::open(Some(&gpu), settings, engine));
            })
            .map_err(|_| VideoError::NoCodec("comprimir"))?;
        Ok(Self(receive))
    }

    /// `None` enquanto abre.
    fn ready(&self) -> Option<Result<Encoder>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(VideoError::NoCodec("comprimir"))),
        }
    }
}

impl LaneWorker {
    fn new(lane: Lane, engine: Engine) -> Self {
        Self {
            lane,
            settings: None,
            engine,
            converter: None,
            encoder: None,
            opening: None,
            worn: false,
            target: None,
            pace: Pace::new(30),
            paced: false,
            budget: Budget::default(),
            fresh: false,
            key_wanted: false,
            hurry: false,
            settling: None,
            sequence: 0,
            last_sent: 0,
            last_key: 0,
            last_time: 0,
            failures: 0,
            checking: None,
            stubborn: false,
        }
    }

    fn forget_gpu(&mut self) {
        self.encoder = None;
        self.opening = None;
        self.converter = None;
        self.settling = None;
        self.target = None;
    }

    fn set(&mut self, settings: Option<LaneSettings>) {
        if self.settings == settings {
            return;
        }
        self.settings = settings;
        let Some(new) = settings else {
            // Desligada: solta o compressor, que a placa tem poucos.
            self.forget_gpu();
            return;
        };
        self.pace.set_fps(new.fps);
        self.fresh = true;
        self.hurry = true;
    }

    /// Daqui a quanto tempo esta versão tem o que fazer, se nada novo chegar.
    fn due_in(&self, now: u64) -> Option<u64> {
        self.settings?;
        let waiting = (self.fresh && self.paced).then(|| self.pace.wait(now));
        let repeat = (self.last_sent + REPEAT_US).saturating_sub(now);
        // Antes de caber no teto, nada feito. E um quadro da fonte que já podia ter ido e não
        // foi só esperava por ele.
        let room = self.budget.wait(now);
        let held = (self.fresh && room > 0).then_some(room);
        let next = waiting.into_iter().chain(held).fold(repeat, u64::min);
        let next = next.max(room);
        Some(match self.opening {
            Some(_) => next.min(OPENING_US),
            None => next,
        })
    }

    /// Manda o quadro, se estiver na hora.
    fn work(&mut self, gpu: &Gpu, latest: &Frame, on_event: &mut dyn FnMut(Sent)) -> Result<()> {
        let Some(settings) = self.settings else {
            return Ok(());
        };
        let now = now_us();
        let wanted = EncoderSettings {
            size: self.canvas(latest.size(), settings, now),
            fps: settings.fps,
            bitrate: settings.bitrate,
        };
        let done = self.renew(gpu, wanted, now, on_event).and_then(|()| {
            if self.encoder.is_none() || !self.is_time(now) {
                return Ok(());
            }
            let new = self.fresh;
            self.send(gpu, latest, now, on_event)?;
            self.failures = 0;
            if new && self.paced {
                self.pace.sent(now);
            }
            self.fresh = false;
            self.last_sent = now;
            Ok(())
        });
        match done {
            Ok(()) => Ok(()),
            Err(VideoError::GpuLost) => Err(VideoError::GpuLost),
            Err(e) => {
                self.failures += 1;
                tracing::warn!("a compressão falhou ({}ª vez): {e}", self.failures);
                self.encoder = None;
                self.opening = None;
                self.converter = None;
                match (self.failures, self.engine) {
                    (..=1, _) => Ok(()),
                    // A placa não está dando conta: passa pro processador.
                    (_, Engine::Auto) => {
                        self.engine = Engine::Processor;
                        self.failures = 0;
                        Ok(())
                    }
                    (..=3, Engine::Processor) => Ok(()),
                    _ => Err(e),
                }
            }
        }
    }

    fn is_time(&self, now: u64) -> bool {
        let new = self.fresh && (!self.paced || self.pace.wait(now) == 0);
        let quiet = now.saturating_sub(self.last_sent);
        (new || quiet >= REPEAT_US || (self.wants_key(now) && quiet >= self.stopped_after()))
            && self.budget.wait(now) == 0
    }

    fn wants_key(&self, now: u64) -> bool {
        self.key_wanted && now.saturating_sub(self.last_key) >= KEY_GAP_US
    }

    /// Dois intervalos sem nada: a fonte parou, e o quadro-chave vai com o último quadro.
    fn stopped_after(&self) -> u64 {
        let fps = self.settings.map_or(1, |s| s.fps);
        (2_000_000 / u64::from(fps)).min(KEY_WAIT_US)
    }

    /// Deixa o compressor como se quer. Abrir um leva até meio segundo, e esperar aqui
    /// congelaria a outra versão e a própria pessoa.
    fn renew(
        &mut self,
        gpu: &Gpu,
        wanted: EncoderSettings,
        now: u64,
        on_event: &mut dyn FnMut(Sent),
    ) -> Result<()> {
        let shape = |s: EncoderSettings| (s.size, s.fps);
        if let Some(result) = self.opening.as_ref().and_then(Opening::ready) {
            self.opening = None;
            let new = result?;
            // Placa com poucas vagas: o de antes ocupava a deste. Solta ele e tenta de novo.
            let crowded = !new.on_card() && self.encoder.as_ref().is_some_and(Encoder::on_card);
            if crowded {
                self.encoder = None;
            } else if shape(new.settings()) == shape(wanted) {
                on_event(Sent::Engine {
                    lane: self.lane,
                    on_card: new.on_card(),
                    name: new.name().to_owned(),
                });
                self.encoder = Some(new);
                self.checking = None;
            }
        }
        if self.opening.is_some() {
            return Ok(());
        }
        if let Some(encoder) = &mut self.encoder {
            let has = encoder.settings();
            let same = !self.worn && shape(has) == shape(wanted);
            if same && has.bitrate == wanted.bitrate {
                return Ok(());
            }
            // Só a taxa mudou: o compressor troca sozinho. Se não der, abre outro.
            if same && !self.stubborn && encoder.set_bitrate(wanted.bitrate) {
                self.checking = Some(RateCheck::new(wanted.bitrate, now));
                return Ok(());
            }
        }
        self.worn = false;
        self.checking = None;
        self.opening = Some(Opening::start(gpu, wanted, self.engine)?);
        Ok(())
    }

    /// O tamanho do vídeo agora. Segura o de antes enquanto a janela ainda está mudando.
    fn canvas(&mut self, image: Size, settings: LaneSettings, now: u64) -> Size {
        let wanted = image.canvas(settings.max);
        let hurry = std::mem::take(&mut self.hurry);
        let size = *self.target.get_or_insert(wanted);
        if hurry || wanted == size {
            self.settling = None;
            self.target = Some(wanted);
            return wanted;
        }
        match self.settling {
            Some((settled, since)) if settled == wanted => {
                if now.saturating_sub(since) >= SETTLE_US {
                    self.settling = None;
                    self.target = Some(wanted);
                    return wanted;
                }
            }
            _ => self.settling = Some((wanted, now)),
        }
        size
    }

    fn send(
        &mut self,
        gpu: &Gpu,
        latest: &Frame,
        now: u64,
        on_event: &mut dyn FnMut(Sent),
    ) -> Result<()> {
        let key = self.wants_key(now);
        let Some(encoder) = &mut self.encoder else {
            return Ok(());
        };
        let size = encoder.settings().size;
        let converter = self
            .converter
            .get_or_insert_with(|| Converter::new(Some(gpu)));
        let mut frame = converter.convert(latest, size, Format::Nv12)?;
        // Um quadro repetido vai com a hora de agora, e a hora nunca volta.
        if !self.fresh {
            frame.time_us = now;
        }
        frame.time_us = frame.time_us.max(self.last_time + 1);
        self.last_time = frame.time_us;
        let encoded = encoder.encode(&frame, key)?;
        if key {
            self.key_wanted = false;
        }
        for Encoded {
            data,
            keyframe,
            time_us,
        } in encoded
        {
            if keyframe {
                self.last_key = now;
                self.key_wanted = false;
            }
            match self.checking.as_mut().and_then(|c| c.add(data.len(), now)) {
                Some(true) => self.checking = None,
                Some(false) => {
                    tracing::warn!("o compressor ignorou a troca de taxa; abrindo outro");
                    self.checking = None;
                    self.stubborn = true;
                    self.worn = true;
                }
                None => {}
            }
            self.sequence += 1;
            self.budget.sent(now);
            on_event(Sent::Packet(
                self.lane,
                Packet {
                    data,
                    keyframe,
                    time_us,
                    sequence: self.sequence,
                },
            ));
        }
        Ok(())
    }
}
