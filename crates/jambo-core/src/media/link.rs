//! Uma conexão de pé com uma pessoa: as tarefas que mandam, recebem e medem.
//!
//! Voz e vídeo têm tarefas separadas, e o iroh põe os datagramas na frente dos streams em
//! cada pacote. O que sobra pra proteger é a fila do roteador: por isso o vídeo sai no
//! ritmo da banda estimada e tem limite do que pode estar em trânsito.

use std::{
    net::{IpAddr, Ipv6Addr, SocketAddr},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use bytes::{Bytes, BytesMut};
use iroh::{
    endpoint::{
        Connection, ConnectionError, ReadError, ReadExactError, RecvStream, SendDatagramError,
        SendStream, VarInt,
    },
    Endpoint, TransportAddr,
};
use tokio::{
    sync::{watch, Notify},
    task::JoinSet,
    time::MissedTickBehavior,
};

use super::{
    control::{
        self, Broken, Control, Hello, Receiving, Sending, ABILITY_RUN, ABILITY_SIDE, MAX_DOORS,
    },
    hub::{code, Shared},
    meter::{
        Bandwidth, Flight, Heard, JitterMeter, LossMeter, Pacer, QueueMeter, RateLimit, ReachMeter,
        WEAK_BPS,
    },
    packet::{self, newer, Datagram, Echo, FrameHead, FRAME_HEADER},
    queue::SoundOut,
    side, trial,
    video::{Verdict, VideoIn, VideoOut},
    Down, LinkFailure, OutSound, SoundPacket, SoundTrack, VideoFrame, VideoTrack,
    MAX_CONTROL_PER_SEC, MAX_STREAMS,
};
use crate::presence::short_id;

/// De quanto em quanto tempo a conexão é conferida.
const TICK: Duration = Duration::from_millis(100);
/// Sem vídeo, mede só a cada tantas voltas.
const CALM: u32 = 5;
/// Sem vídeo, uma sonda a cada tanto. Com ele, bem mais.
const CALM_PROBE: Duration = Duration::from_millis(250);
const PROBE_EVERY: Duration = Duration::from_millis(25);
/// Na internet fraca as próprias sondas pesam. E com o vídeo parado não há pressa.
const WEAK_PROBE: Duration = Duration::from_millis(50);
const STUCK_PROBE: Duration = Duration::from_millis(100);
/// De quanto em quanto tempo a banda é refeita.
const MEASURE_EVERY: Duration = Duration::from_millis(90);
/// Vídeo que parou de sair há mais que isso não mede mais nada.
const VIDEO_AGO: Duration = Duration::from_secs(1);
/// Um quadro sai em pedaços de 10 ms de banda, entre estes tamanhos: a voz pode ter que
/// esperar um deles.
const CHUNK: (u64, u64) = (1_200, 8 * 1024);
/// Janela de recepção de quem a presença já confirmou.
const WINDOW: u32 = 3 * 1024 * 1024;
/// Quanto esperar o resto de um quadro que já começou.
const FRAME_STALL: Duration = Duration::from_secs(10);
/// Mensagens que mando por segundo. Menos que o limite de quem recebe.
const SPEAK_PER_SEC: u32 = 40;
/// Jambos esperando pra sair.
const MAX_JAMBOS: usize = 16;
/// O mínimo entre uma batida a pedido e outra.
const KNOCK_EVERY: Duration = Duration::from_secs(10);
/// De quanto em quanto tempo ligar numa porta nova da mesma pessoa.
const VISIT_EVERY: Duration = Duration::from_secs(4);

pub(super) const VIDEO: [VideoTrack; 2] = [VideoTrack::Camera, VideoTrack::Screen];

/// O controle passa na frente, depois a câmera e por fim a tela.
pub(super) const CONTROL_PRIORITY: i32 = 10;
const PRIORITY: [i32; 2] = [2, 1];

/// Uma câmera ou tela minha indo pra essa pessoa.
#[derive(Debug)]
struct Lane {
    state: Mutex<VideoOut>,
    ready: Notify,
    /// Sobe quando o grupo em andamento é abandonado.
    cut: watch::Sender<u64>,
}

/// O que falta dizer na trilha de controle. O que é estado guarda só o último.
#[derive(Debug, Default)]
struct Speech {
    want: Option<[bool; 2]>,
    sending: Option<Sending>,
    activity: Option<(bool, Vec<[u8; 32]>)>,
    need_key: [bool; 2],
    receiving: Option<Receiving>,
    jambos: std::collections::VecDeque<Control>,
    knock: Option<Vec<SocketAddr>>,
    side: Option<[u8; 32]>,
}

impl Speech {
    fn next(&mut self) -> Option<Control> {
        if let Some([camera, screen]) = self.want.take() {
            return Some(Control::Want { camera, screen });
        }
        if let Some(sending) = self.sending.take() {
            return Some(Control::Sending(sending));
        }
        if let Some((talking, viewing)) = self.activity.take() {
            return Some(Control::Activity { talking, viewing });
        }
        for (track, need) in VIDEO.into_iter().zip(&mut self.need_key) {
            if std::mem::take(need) {
                return Some(Control::NeedKey(track));
            }
        }
        if let Some(jambo) = self.jambos.pop_front() {
            return Some(jambo);
        }
        if let Some(at) = self.knock.take() {
            return Some(Control::Knock(at));
        }
        if let Some(side) = self.side.take() {
            return Some(Control::Side(side));
        }
        self.receiving.take().map(Control::Receiving)
    }
}

/// Uma trilha de som chegando.
#[derive(Debug)]
struct SoundIn {
    epoch: Option<u16>,
    rate: RateLimit,
    loss: LossMeter,
    jitter: JitterMeter,
}

impl SoundIn {
    fn new(now: Instant) -> Self {
        Self {
            epoch: None,
            // São 50 por segundo, com folga pro que se junta no caminho.
            rate: RateLimit::new(100, 200, now),
            jitter: JitterMeter::default(),
            loss: LossMeter::default(),
        }
    }
}

/// As épocas das minhas trilhas nesta conexão: som (voz e som da tela) e vídeo.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Epochs {
    pub(super) sound: [Option<u16>; 2],
    pub(super) video: [Option<u16>; 2],
}

/// O som saindo pra essa pessoa.
#[derive(Debug, Default)]
struct SoundLine {
    out: SoundOut,
    epoch: [Option<u16>; 2],
    seq: [u32; 2],
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Numbers {
    pub(super) relayed: bool,
    /// O caminho direto não sai da rede de casa.
    pub(super) nearby: bool,
    /// Há outro caminho aberto além do usado.
    spare: bool,
    pub(super) rtt: Option<Duration>,
    pub(super) queue_out: Option<Duration>,
    pub(super) loss_in: Option<f64>,
    pub(super) loss_out: Option<f64>,
    /// Perda no caminho, contada pelo iroh. Inclui o que só chegou fora de ordem.
    path_loss: f64,
}

#[derive(Debug)]
pub(super) struct Link {
    pub(super) who: Arc<str>,
    key: [u8; 32],
    pub(super) conn: Connection,
    /// Qual abertura do app da pessoa está do outro lado.
    pub(super) run: Option<u32>,
    /// O app dela sabe abrir porta nova.
    pub(super) sides: bool,
    sound: Mutex<SoundLine>,
    sound_ready: Notify,
    probe_due: AtomicBool,
    echo_due: Mutex<Option<Echo>>,
    /// Voltou um eco: talvez já caiba mais vídeo.
    echoed: Notify,
    probe_rate: Mutex<RateLimit>,
    video_began: Notify,
    speech: Mutex<Speech>,
    speech_ready: Notify,
    lanes: [Lane; 2],
    video_in: [Mutex<VideoIn>; 2],
    sound_in: [Mutex<SoundIn>; 2],
    theirs: Mutex<Sending>,
    queue: Mutex<QueueMeter>,
    flight: Mutex<Flight>,
    reach: Mutex<ReachMeter>,
    measured: Mutex<Option<Instant>>,
    /// Sondas de antes disso podem ter ido pelo caminho antigo.
    path_since: AtomicU64,
    pace: Mutex<Pacer>,
    band: Mutex<Bandwidth>,
    numbers: Mutex<Numbers>,
    heard_us: AtomicU64,
    strikes: Mutex<RateLimit>,
    /// O que veio certo, mas depressa demais.
    excess: Mutex<RateLimit>,
    /// Por que este lado fechou.
    ending: Mutex<Option<Down>>,
    /// Nada mais daqui vale: a pessoa saiu, ou outra conexão tomou o lugar.
    over: AtomicBool,
    /// Quadros que o app não conseguiu abrir.
    spoiled: Mutex<RateLimit>,
    /// A última vez que bati nos endereços que ela pediu.
    knocked: Mutex<Option<Instant>>,
    /// A última vez que liguei numa porta nova dela.
    visited: Mutex<Option<Instant>>,
    /// Os endereços dela, do último pedido.
    doors: Mutex<Vec<SocketAddr>>,
}

impl Link {
    /// `key` é a da pessoa. Numa porta nova, a da conexão é outra.
    pub(super) fn new(
        who: Arc<str>,
        key: [u8; 32],
        conn: Connection,
        hello: &Hello,
        now_us: u64,
    ) -> Self {
        let now = Instant::now();
        Self {
            who,
            key,
            conn,
            run: hello.get(ABILITY_RUN),
            sides: hello.get(ABILITY_SIDE).is_some(),
            sound: Mutex::default(),
            sound_ready: Notify::new(),
            probe_due: AtomicBool::new(true),
            echo_due: Mutex::default(),
            echoed: Notify::new(),
            probe_rate: Mutex::new(RateLimit::new(100, 200, now)),
            video_began: Notify::new(),
            speech: Mutex::default(),
            speech_ready: Notify::new(),
            lanes: VIDEO.map(|track| Lane {
                state: Mutex::new(VideoOut::new(track)),
                ready: Notify::new(),
                cut: watch::Sender::new(0),
            }),
            video_in: VIDEO.map(|_| Mutex::new(VideoIn::new(now))),
            sound_in: [(); 2].map(|()| Mutex::new(SoundIn::new(now))),
            theirs: Mutex::default(),
            queue: Mutex::default(),
            flight: Mutex::default(),
            reach: Mutex::default(),
            measured: Mutex::default(),
            path_since: AtomicU64::new(0),
            pace: Mutex::new(Pacer::new(now)),
            band: Mutex::new(Bandwidth::new(now)),
            numbers: Mutex::default(),
            heard_us: AtomicU64::new(now_us),
            // Uns poucos estragos passam; uma enxurrada derruba.
            strikes: Mutex::new(RateLimit::new(5, 100, now)),
            // Um PC que travou recebe uns 30 s de uma vez ao voltar.
            excess: Mutex::new(RateLimit::new(50, 3_000, now)),
            ending: Mutex::new(None),
            over: AtomicBool::new(false),
            spoiled: Mutex::new(RateLimit::new(2, 30, now)),
            knocked: Mutex::default(),
            visited: Mutex::default(),
            doors: Mutex::default(),
        }
    }

    /// Fecha daqui, com o motivo que este lado vai contar.
    pub(super) fn close(&self, code: u32, why: Down) {
        self.ending.lock().unwrap().get_or_insert(why);
        self.conn.close(code.into(), b"");
    }

    pub(super) fn numbers(&self) -> Numbers {
        *self.numbers.lock().unwrap()
    }

    pub(super) fn bandwidth(&self) -> Option<u64> {
        self.band.lock().unwrap().measured()
    }

    pub(super) fn bandwidth_is_floor(&self) -> bool {
        self.band.lock().unwrap().is_floor(Instant::now())
    }

    pub(super) fn key(&self) -> [u8; 32] {
        self.key
    }

    /// O que chegar daqui em diante não vai pro app.
    pub(super) fn retire(&self) {
        self.over.store(true, Ordering::Release);
    }

    fn is_over(&self) -> bool {
        self.over.load(Ordering::Acquire)
    }

    /// Emudeceu, mas há outro caminho aberto: outra conexão pode dar certo por ele.
    pub(super) fn has_spare(&self) -> bool {
        self.numbers().spare
    }

    /// O app não conseguiu abrir o que veio. Quem insiste perde a conexão.
    pub(super) fn report_bad(&self) {
        if !self.spoiled.lock().unwrap().allow(Instant::now()) {
            tracing::warn!(de = %short_id(&self.who), "imagens demais que não abrem, fechando");
            self.close(code::GARBAGE, Down::Failed(LinkFailure::BadData));
        }
    }

    /// Quanto a chegada da voz dela varia.
    pub(super) fn jitter(&self) -> Option<Duration> {
        let sound = self.sound_in[SoundTrack::Voice as usize].lock().unwrap();
        sound.jitter.get()
    }

    /// Há quanto tempo não chega nada.
    pub(super) fn silent(&self, now_us: u64) -> Duration {
        Duration::from_micros(now_us.saturating_sub(self.heard_us.load(Ordering::Relaxed)))
    }

    pub(super) fn push_sound(&self, track: SoundTrack, packet: &OutSound, now: Instant) {
        // Com fila no caminho, o som da tela atrasaria a voz.
        if track == SoundTrack::Screen && self.band.lock().unwrap().is_tight(now) {
            return;
        }
        {
            let mut line = self.sound.lock().unwrap();
            let at = track as usize;
            let Some(epoch) = line.epoch[at] else { return };
            let seq = line.seq[at];
            line.seq[at] = seq.wrapping_add(1);
            let bytes = packet::sound(track, epoch, seq, packet);
            line.out.push(track, bytes, now);
        }
        self.sound_ready.notify_one();
    }

    /// As minhas trilhas ligadas. Época nova recomeça a sequência.
    pub(super) fn set_epochs(&self, epochs: Epochs) {
        {
            let mut line = self.sound.lock().unwrap();
            for at in 0..2 {
                if line.epoch[at] != epochs.sound[at] {
                    line.epoch[at] = epochs.sound[at];
                    line.seq[at] = 0;
                }
            }
        }
        for track in VIDEO {
            self.set_lane(track, |lane| lane.0 = epochs.video[track as usize]);
        }
        self.say(|speech| {
            speech.sending = Some(Sending {
                voice: epochs.sound[0],
                screen_sound: epochs.sound[1],
                camera: epochs.video[0],
                screen: epochs.video[1],
            })
        });
    }

    pub(super) fn push_video(
        &self,
        track: VideoTrack,
        layer: super::Layer,
        frame: &super::OutFrame,
        now: Instant,
    ) -> bool {
        let lane = &self.lanes[track as usize];
        let queued = lane.state.lock().unwrap().push(layer, frame, now);
        if queued {
            lane.ready.notify_one();
            self.video_began.notify_one();
        }
        queued
    }

    /// Larga o grupo em andamento.
    pub(super) fn cut(&self, track: VideoTrack) {
        let lane = &self.lanes[track as usize];
        lane.state.lock().unwrap().abandon();
        lane.cut.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// Muda o que vai pra essa pessoa: `(época, ela quer ver, versão)`.
    pub(super) fn set_lane(
        &self,
        track: VideoTrack,
        change: impl FnOnce(&mut (Option<u16>, bool, Option<super::Layer>)),
    ) {
        let lane = &self.lanes[track as usize];
        let stopped = {
            let mut state = lane.state.lock().unwrap();
            let mut now = state.state();
            change(&mut now);
            state.set(now.0, now.1, now.2)
        };
        if stopped {
            lane.cut.send_modify(|n| *n = n.wrapping_add(1));
        }
    }

    pub(super) fn needs_key(&self, track: VideoTrack) -> Option<super::Layer> {
        // Com o caminho cheio ele não sairia. Quando couber, `watch_over` pede.
        if self.is_stuck() {
            return None;
        }
        self.lanes[track as usize].state.lock().unwrap().needs_key()
    }

    /// A minha tela está indo pra essa pessoa: ligada, querida e com versão escolhida.
    pub(super) fn shows_screen(&self) -> bool {
        self.lanes[VideoTrack::Screen as usize]
            .state
            .lock()
            .unwrap()
            .is_served()
    }

    pub(super) fn they_want(&self) -> [bool; 2] {
        VIDEO.map(|track| self.lanes[track as usize].state.lock().unwrap().wanted())
    }

    pub(super) fn say_want(&self, want: [bool; 2]) {
        for (video, on) in self.video_in.iter().zip(want) {
            let mut video = video.lock().unwrap();
            if on && !video.want {
                video.wait_key();
            }
            video.want = on;
        }
        self.say(|speech| speech.want = Some(want));
    }

    pub(super) fn say_activity(&self, talking: bool, viewing: Vec<[u8; 32]>) {
        self.say(|speech| speech.activity = Some((talking, viewing)));
    }

    pub(super) fn say_jambo(&self, jambo: Control) {
        self.say(|speech| {
            if speech.jambos.len() < MAX_JAMBOS {
                speech.jambos.push_back(jambo);
            }
        });
    }

    /// Pede pra ela bater primeiro no roteador deste PC.
    pub(super) fn ask_knock(&self, at: Vec<SocketAddr>) {
        self.say(|speech| speech.knock = Some(at));
    }

    /// Conta que abri uma porta nova pra ela.
    pub(super) fn say_side(&self, side: [u8; 32]) {
        self.say(|speech| speech.side = Some(side));
    }

    /// Ela abriu uma porta nova: liga lá, sem mexer nesta conversa.
    fn visit(self: &Arc<Self>, shared: &Arc<Shared>, side: [u8; 32]) {
        let mut last = self.visited.lock().unwrap();
        let soon = last.is_some_and(|last| last.elapsed() < VISIT_EVERY);
        if soon || !self.numbers().relayed {
            return;
        }
        *last = Some(Instant::now());
        tokio::spawn(side::visit(shared.clone(), self.clone(), side));
    }

    /// Bate no roteador dela, pra o daqui deixar entrar o que ela mandar logo depois. O iroh só bate
    /// na vez dele, e alguns roteadores estranham quem chega antes de eles terem chamado (ADR 0027).
    fn knock_first(&self, shared: &Shared, at: Vec<SocketAddr>) {
        let at: Vec<_> = at.into_iter().filter(|at| is_outside(at.ip())).collect();
        let mut last = self.knocked.lock().unwrap();
        let soon = last.is_some_and(|last| last.elapsed() < KNOCK_EVERY);
        if soon || at.is_empty() || !self.numbers().relayed {
            return;
        }
        *last = Some(Instant::now());
        self.try_doors(shared, Some(at));
    }

    /// Bate nos endereços dela e registra se ela atendeu. `asked`: os que ela acabou de mandar. Sem
    /// eles, valem os do último pedido dela, se já houve um.
    pub(super) fn try_doors(&self, shared: &Shared, asked: Option<Vec<SocketAddr>>) {
        let was_asked = asked.is_some();
        let mut doors = self.doors.lock().unwrap();
        if let Some(asked) = asked {
            *doors = asked;
        }
        if doors.is_empty() {
            return;
        }
        let (endpoint, door) = (shared.endpoint.clone(), shared.door.clone());
        let (who, at) = (self.who.clone(), doors.clone());
        tokio::spawn(async move { trial::run(endpoint, door, &who, at, was_asked).await });
    }

    /// A imagem estragou aqui. O pedido sai na próxima volta, junto com os outros.
    pub(super) fn wait_key(&self, track: VideoTrack) {
        self.video_in[track as usize].lock().unwrap().wait_key();
    }

    fn say(&self, change: impl FnOnce(&mut Speech)) {
        change(&mut self.speech.lock().unwrap());
        self.speech_ready.notify_one();
    }

    fn heard(&self, now_us: u64) {
        self.heard_us.store(now_us, Ordering::Relaxed);
    }

    /// Voltou o eco de uma sonda: refaz a fila, o que está em trânsito e a banda.
    fn hear_echo(&self, now_us: u64, echo: Echo) {
        let now = Instant::now();
        if !self.flight.lock().unwrap().echo(echo.sent_us, now_us)
            || echo.sent_us < self.path_since.load(Ordering::Relaxed)
        {
            return;
        }
        let queue = {
            let mut meter = self.queue.lock().unwrap();
            meter.add(now, echo.sent_us, echo.arrived_us);
            if !meter.is_ready() {
                return;
            }
            Duration::from_micros(meter.queue_us().into())
        };
        let reached = {
            let mut reach = self.reach.lock().unwrap();
            reach.echo(echo.sent_us, echo.bytes);
            reach.loss()
        };
        let loss = {
            let mut numbers = self.numbers.lock().unwrap();
            numbers.queue_out = Some(queue);
            // Só é perda o que o iroh deu por perdido e também não chegou lá.
            numbers.path_loss.min(reached)
        };
        self.echoed.notify_waiters();
        if !self.sent_video(now) {
            self.band.lock().unwrap().hold(now, queue);
            return;
        }
        let mut measured = self.measured.lock().unwrap();
        if measured.is_some_and(|at| now.saturating_duration_since(at) < MEASURE_EVERY) {
            return;
        }
        *measured = Some(now);
        self.band.lock().unwrap().hear(
            now,
            Heard {
                at_us: echo.arrived_us,
                bytes: echo.bytes,
                queue,
                loss,
                rtt: Duration::from_micros(now_us.saturating_sub(echo.sent_us)),
            },
        );
    }

    fn sent_video(&self, now: Instant) -> bool {
        let last = self.flight.lock().unwrap().last_out;
        last.is_some_and(|at| now.saturating_duration_since(at) < VIDEO_AGO)
    }

    /// O caminho mudou: a fila e a ida e volta são outras. A banda também, a não ser que os dois
    /// sejam diretos, ou o mesmo refeito: aí são as mesmas duas internets.
    fn new_path(&self, now_us: u64, keeps_band: bool) {
        self.path_since.store(now_us, Ordering::Relaxed);
        *self.queue.lock().unwrap() = QueueMeter::default();
        self.flight.lock().unwrap().new_path();
        *self.reach.lock().unwrap() = ReachMeter::default();
        {
            let mut band = self.band.lock().unwrap();
            if keeps_band {
                band.new_address();
            } else {
                *band = Bandwidth::new(Instant::now());
            }
        }
        self.numbers.lock().unwrap().queue_out = None;
        self.echoed.notify_waiters();
    }

    /// Chegou algo que não segue as regras. Quem insiste perde a conexão.
    fn strike(&self, what: &str) {
        let forgiven = self.strikes.lock().unwrap().allow(Instant::now());
        if !forgiven {
            tracing::warn!(de = %short_id(&self.who), "muitos dados estragados ({what}), fechando");
            self.close(code::GARBAGE, Down::Failed(LinkFailure::BadData));
        }
    }

    /// Chegou mais do que o limite, mas dentro das regras: só é jogado fora. Um PC ocupado junta
    /// o que chega e entrega de uma vez. Quem não para conta como estrago.
    fn too_much(&self, what: &str) {
        if !self.excess.lock().unwrap().allow(Instant::now()) {
            self.strike(what);
        }
    }

    fn receives_video(&self) -> bool {
        let theirs = *self.theirs.lock().unwrap();
        let on = [theirs.camera, theirs.screen];
        self.video_in
            .iter()
            .zip(on)
            .any(|(video, on)| on.is_some() && video.lock().unwrap().want)
    }

    /// Eu pedi a tela dela, e ela disse que está mandando tela e som nesta época.
    fn expects_screen_sound(&self, epoch: u16) -> bool {
        let theirs = *self.theirs.lock().unwrap();
        theirs.screen.is_some()
            && theirs.screen_sound == Some(epoch)
            && self.video_in[VideoTrack::Screen as usize]
                .lock()
                .unwrap()
                .want
    }

    /// A fila no caminho não deixa sair vídeo nenhum.
    fn is_stuck(&self) -> bool {
        self.band.lock().unwrap().pace() == 0
    }

    pub(super) fn sends_video(&self) -> bool {
        self.lanes
            .iter()
            .any(|lane| lane.state.lock().unwrap().flowing())
    }
}

/// Segura a conexão de pé e devolve por que ela acabou. `welcome` é de quem tem o id menor:
/// avisa que é esta que vale.
pub(super) async fn run(
    shared: Arc<Shared>,
    link: Arc<Link>,
    send: SendStream,
    recv: RecvStream,
    welcome: bool,
) -> Down {
    // A presença confirmou: a janela apertada de quem está chegando não serve pro vídeo.
    link.conn.set_max_concurrent_uni_streams(MAX_STREAMS.into());
    link.conn.set_receive_window(WINDOW.into());
    let mut tasks = JoinSet::new();
    tasks.spawn(speak(link.clone(), send, welcome));
    tasks.spawn(listen(shared.clone(), link.clone(), recv));
    tasks.spawn(send_sound(shared.clone(), link.clone()));
    tasks.spawn(hear_datagrams(shared.clone(), link.clone()));
    tasks.spawn(accept_video(shared.clone(), link.clone()));
    for track in VIDEO {
        tasks.spawn(send_video(shared.clone(), link.clone(), track));
    }
    tasks.spawn(probe(link.clone()));
    tasks.spawn(watch_over(shared, link.clone()));

    // As tarefas param quando a conexão fecha, e quem acha um defeito fecha ela.
    let error = link.conn.closed().await;
    let ending = *link.ending.lock().unwrap();
    ending.unwrap_or_else(|| why(&error))
}

/// O motivo de uma conexão ter acabado do outro lado ou no caminho.
fn why(error: &ConnectionError) -> Down {
    match error {
        ConnectionError::ApplicationClosed(close)
            if close.error_code == VarInt::from(code::LEFT) =>
        {
            Down::Left
        }
        ConnectionError::ApplicationClosed(close)
            if close.error_code == VarInt::from(code::GARBAGE) =>
        {
            Down::Failed(LinkFailure::Refused)
        }
        ConnectionError::ApplicationClosed(close)
            if close.error_code == VarInt::from(code::TWIN) =>
        {
            Down::Failed(LinkFailure::OpenElsewhere)
        }
        ConnectionError::ApplicationClosed(_) => Down::Failed(LinkFailure::ClosedThere),
        _ => Down::Failed(LinkFailure::Silent),
    }
}

async fn speak(link: Arc<Link>, mut send: SendStream, welcome: bool) {
    if welcome && control::write(&mut send, &Control::Welcome).await.is_err() {
        return;
    }
    let mut rate = RateLimit::new(SPEAK_PER_SEC, SPEAK_PER_SEC, Instant::now());
    loop {
        let next = link.speech.lock().unwrap().next();
        let Some(message) = next else {
            link.speech_ready.notified().await;
            continue;
        };
        while !rate.allow(Instant::now()) {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        if control::write(&mut send, &message).await == Err(Broken::Closed) {
            return;
        }
    }
}

async fn listen(shared: Arc<Shared>, link: Arc<Link>, mut recv: RecvStream) {
    let mut rate = RateLimit::new(MAX_CONTROL_PER_SEC, MAX_CONTROL_PER_SEC * 2, Instant::now());
    loop {
        let bytes = match control::read(&mut recv).await {
            Ok(bytes) => bytes,
            // Sem saber onde começa a próxima não dá pra continuar. E uma conexão de pé sem
            // a trilha de controle não serve.
            Err(broken) => {
                let (code, why) = match broken {
                    Broken::Garbage => (code::GARBAGE, LinkFailure::BadData),
                    Broken::Closed => (code::SILENT, LinkFailure::ClosedThere),
                };
                if link.conn.close_reason().is_none() {
                    link.close(code, Down::Failed(why));
                }
                return;
            }
        };
        shared.until_linked(&link.key).await;
        link.heard(shared.now_us());
        if !rate.allow(Instant::now()) {
            link.too_much("mensagens demais");
            continue;
        }
        match control::decode(&bytes) {
            Ok(Some(message)) => obey(&shared, &link, message),
            Ok(None) => {}
            Err(_) => link.strike("mensagem de controle"),
        }
    }
}

fn obey(shared: &Arc<Shared>, link: &Arc<Link>, message: Control) {
    match message {
        // Só valem no começo.
        Control::Hello(_) | Control::Welcome => {}
        Control::Want { camera, screen } => {
            link.set_lane(VideoTrack::Camera, |lane| lane.1 = camera);
            link.set_lane(VideoTrack::Screen, |lane| lane.1 = screen);
            shared.wanted(link, camera, screen);
        }
        Control::NeedKey(track) => {
            link.lanes[track as usize].state.lock().unwrap().ask();
            shared.ask_keys();
        }
        Control::Receiving(heard) => {
            let loss = f64::from(heard.lost.min(1_000)) / 1_000.0;
            for (track, seq) in VIDEO.into_iter().zip([heard.camera, heard.screen]) {
                if let Some(seq) = seq {
                    link.lanes[track as usize]
                        .state
                        .lock()
                        .unwrap()
                        .confirm(seq);
                }
            }
            link.numbers.lock().unwrap().loss_out = Some(loss);
        }
        Control::Activity { talking, viewing } => shared.activity(link, talking, &viewing),
        Control::Jambo { at, on, x, y } => shared.jambo(link, at, on, x, y),
        Control::Knock(at) => link.knock_first(shared, at),
        Control::Side(side) => link.visit(shared, side),
        Control::Sending(sending) => {
            *link.theirs.lock().unwrap() = sending;
            shared.sending(link, sending);
        }
    }
}

async fn send_sound(shared: Arc<Shared>, link: Arc<Link>) {
    loop {
        let echo = link.echo_due.lock().unwrap().take();
        let bytes = if let Some(echo) = echo {
            Some(packet::echo(echo))
        } else if link.probe_due.swap(false, Ordering::Relaxed) {
            let now_us = shared.now_us();
            link.flight.lock().unwrap().probe(now_us);
            let out = link.conn.stats().udp_tx.bytes;
            link.reach.lock().unwrap().probe(now_us, out);
            Some(packet::probe(now_us))
        } else {
            link.sound.lock().unwrap().out.pop(Instant::now())
        };
        let Some(bytes) = bytes else {
            link.sound_ready.notified().await;
            continue;
        };
        match link.conn.send_datagram_wait(bytes).await {
            Ok(()) => {}
            // Não coube no caminho de agora. O próximo pode caber.
            Err(SendDatagramError::TooLarge) => {
                tracing::debug!(para = %short_id(&link.who), "pacote de som grande demais pro caminho");
            }
            Err(_) => return,
        }
    }
}

async fn hear_datagrams(shared: Arc<Shared>, link: Arc<Link>) {
    while let Ok(bytes) = link.conn.read_datagram().await {
        if shared.is_cut(&link.key) {
            continue;
        }
        let now_us = shared.now_us();
        link.heard(now_us);
        match packet::read_datagram(&bytes) {
            Ok(Datagram::Probe { sent_us }) => {
                if !link.probe_rate.lock().unwrap().allow(Instant::now()) {
                    link.too_much("sondas demais");
                    continue;
                }
                *link.echo_due.lock().unwrap() = Some(Echo {
                    sent_us,
                    arrived_us: now_us,
                    bytes: link.conn.stats().udp_rx.bytes,
                });
                link.sound_ready.notify_one();
            }
            Ok(Datagram::Echo(echo)) => link.hear_echo(now_us, echo),
            Ok(Datagram::Sound {
                track,
                level_db,
                last,
                epoch,
                seq,
                time_us,
                data,
            }) => {
                // O som da tela só entra de quem eu pedi pra ver.
                if track == SoundTrack::Screen && !link.expects_screen_sound(epoch) {
                    continue;
                }
                {
                    let mut sound = link.sound_in[track as usize].lock().unwrap();
                    if !sound.rate.allow(Instant::now()) {
                        drop(sound);
                        link.too_much("som demais");
                        continue;
                    }
                    if sound.epoch.is_some_and(|now| newer(now, epoch)) {
                        continue;
                    }
                    sound.epoch = Some(epoch);
                    sound.loss.add(epoch, seq);
                    sound.jitter.add(epoch, time_us, shared.now_us());
                }
                let packet = SoundPacket {
                    who: link.who.clone(),
                    track,
                    epoch,
                    seq,
                    time_us,
                    level_db,
                    last,
                    data,
                };
                let source = (link.key, track as u8);
                shared.sound.push(source, packet, || !link.is_over());
            }
            Ok(Datagram::Unknown) => {}
            Err(_) => link.strike("datagrama"),
        }
    }
}

/// Manda os quadros de uma câmera ou tela, um grupo por stream.
async fn send_video(shared: Arc<Shared>, link: Arc<Link>, track: VideoTrack) {
    let lane = &link.lanes[track as usize];
    let mut cut = lane.cut.subscribe();
    let mut seen = *cut.borrow_and_update();
    let mut stream: Option<SendStream> = None;
    loop {
        let now = *cut.borrow_and_update();
        if now != seen {
            seen = now;
            abandon(&mut stream);
        }
        let job = lane.state.lock().unwrap().pop();
        let Some(job) = job else {
            tokio::select! {
                _ = lane.ready.notified() => {}
                _ = cut.changed() => abandon(&mut stream),
            }
            continue;
        };
        if job.head.key {
            if let Some(mut old) = stream.take() {
                let _ = old.finish();
            }
            tokio::select! {
                opened = link.conn.open_uni() => match opened {
                    Ok(new) => {
                        let _ = new.set_priority(PRIORITY[track as usize]);
                        stream = Some(new);
                    }
                    Err(_) => return,
                },
                _ = cut.changed() => continue,
            }
        }
        let Some(open) = stream.as_mut() else {
            continue;
        };
        let sent = tokio::select! {
            sent = send_frame(&shared, &link, open, job.head, job.data) => sent,
            _ = cut.changed() => {
                abandon(&mut stream);
                continue;
            }
        };
        if !sent {
            if link.conn.close_reason().is_some() {
                return;
            }
            // A pessoa mandou parar este grupo.
            stream = None;
            link.cut(track);
        }
    }
}

fn abandon(stream: &mut Option<SendStream>) {
    if let Some(mut stream) = stream.take() {
        let _ = stream.reset(code::ABANDONED.into());
    }
}

/// Manda um quadro no ritmo da banda. Devolve `false` se o stream parou.
async fn send_frame(
    shared: &Shared,
    link: &Link,
    stream: &mut SendStream,
    head: FrameHead,
    data: Bytes,
) -> bool {
    let mut left = data;
    let mut part = head.write();
    loop {
        let pace = room(shared, link).await;
        let at = link
            .pace
            .lock()
            .unwrap()
            .reserve(Instant::now(), part.len(), pace);
        tokio::time::sleep_until(at.into()).await;
        link.flight.lock().unwrap().sent(Instant::now(), part.len());
        if stream.write_chunk(part).await.is_err() {
            return false;
        }
        if left.is_empty() {
            return true;
        }
        let most = (pace / 8 / 100).clamp(CHUNK.0, CHUNK.1) as usize;
        part = left.split_to(left.len().min(most));
    }
}

/// Espera caber mais vídeo no caminho e devolve o ritmo. Com a fila cheia só a voz passa.
async fn room(shared: &Shared, link: &Link) -> u64 {
    loop {
        let echoed = link.echoed.notified();
        let (pace, bps) = {
            let band = link.band.lock().unwrap();
            (band.pace(), band.bps())
        };
        let now_us = shared.now_us();
        if pace > 0 && link.flight.lock().unwrap().has_room(bps, now_us) {
            return pace;
        }
        // Sem eco nenhum por um tempo o caminho morreu, e quem cuida disso é `watch_over`.
        let _ = tokio::time::timeout(TICK, echoed).await;
    }
}

/// Sonda o caminho: é o que mede a fila, a vazão e a ida e volta.
async fn probe(link: Arc<Link>) {
    loop {
        let every = if link.sends_video() || link.sent_video(Instant::now()) {
            let band = link.band.lock().unwrap();
            match (band.pace(), band.bps()) {
                (0, _) => STUCK_PROBE,
                (_, ..WEAK_BPS) => WEAK_PROBE,
                _ => PROBE_EVERY,
            }
        } else {
            CALM_PROBE
        };
        link.probe_due.store(true, Ordering::Relaxed);
        link.sound_ready.notify_one();
        tokio::select! {
            _ = tokio::time::sleep(every) => {}
            // Começou um vídeo no meio da espera longa.
            _ = link.video_began.notified(), if every == CALM_PROBE => {}
        }
    }
}

async fn accept_video(shared: Arc<Shared>, link: Arc<Link>) {
    let mut groups = JoinSet::new();
    loop {
        tokio::select! {
            stream = link.conn.accept_uni() => {
                let Ok(mut stream) = stream else { return };
                if groups.len() >= MAX_STREAMS as usize {
                    let _ = stream.stop(code::ABANDONED.into());
                    link.too_much("streams demais");
                    continue;
                }
                groups.spawn(read_group(shared.clone(), link.clone(), stream));
            }
            Some(_) = groups.join_next() => {}
        }
    }
}

/// Lê os quadros de um grupo até ele acabar ou deixar de servir.
async fn read_group(shared: Arc<Shared>, link: Arc<Link>, mut stream: RecvStream) {
    let mut before: Option<FrameHead> = None;
    loop {
        let mut head = [0; FRAME_HEADER];
        match stream.read_exact(&mut head).await {
            Ok(()) => {}
            Err(ReadExactError::FinishedEarly(0)) => return,
            Err(ReadExactError::FinishedEarly(_)) => {
                link.strike("quadro cortado");
                return;
            }
            Err(ReadExactError::ReadError(error)) => {
                // Quem manda largou o grupo: só volta num quadro-chave.
                if let (ReadError::Reset(_), Some(last)) = (error, before) {
                    lost(&link, last);
                }
                return;
            }
        }
        let head = match FrameHead::read(&head) {
            Ok(Some(head)) => head,
            unknown => {
                let _ = stream.stop(code::ABANDONED.into());
                // Uma trilha que esta versão não conhece não é defeito.
                if unknown.is_err() {
                    link.strike("cabeçalho de quadro");
                }
                return;
            }
        };
        let video = &link.video_in[head.track as usize];
        let verdict = video.lock().unwrap().check(&head, before, Instant::now());
        if verdict != Verdict::Take {
            let _ = stream.stop(code::ABANDONED.into());
            if verdict == Verdict::Bad {
                link.strike("quadro fora das regras");
                lost(&link, head);
            }
            return;
        }
        let data = tokio::time::timeout(
            FRAME_STALL,
            read_data(&shared, &link, &mut stream, head.len),
        );
        let Ok(Some(data)) = data.await else {
            let _ = stream.stop(code::ABANDONED.into());
            lost(&link, head);
            return;
        };
        if video.lock().unwrap().arrive(&head) {
            let source = (link.key, head.track as u8);
            let frame = VideoFrame {
                who: link.who.clone(),
                track: head.track,
                layer: head.layer,
                epoch: head.epoch,
                seq: head.seq,
                time_us: head.time_us,
                key: head.key,
                data,
            };
            if !shared.video.try_push(source, frame, || !link.is_over()) {
                // O app parou de buscar. Metade de um grupo não serve pra nada.
                shared.video.forget(source);
                video.lock().unwrap().wait_key();
            }
        }
        before = Some(head);
    }
}

/// Este grupo não continua. Se já chegou um mais novo, não faz falta.
fn lost(link: &Link, head: FrameHead) {
    let mut video = link.video_in[head.track as usize].lock().unwrap();
    if video.last().is_none_or(|last| last <= head.seq) {
        video.wait_key();
    }
}

async fn read_data(
    shared: &Shared,
    link: &Link,
    stream: &mut RecvStream,
    len: usize,
) -> Option<Bytes> {
    let mut data = BytesMut::with_capacity(len);
    while data.len() < len {
        let chunk = stream.read_chunk(len - data.len()).await.ok()??;
        shared.until_linked(&link.key).await;
        link.heard(shared.now_us());
        data.extend_from_slice(&chunk);
    }
    Some(data.freeze())
}

/// Confere a conexão: mede, percebe atraso e silêncio, e pede o que falta.
async fn watch_over(shared: Arc<Shared>, link: Arc<Link>) {
    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let since = Instant::now();
    let mut turn: u32 = 0;
    let mut packets = (0, 0);
    let mut path_now = None;
    let mut route = None;
    let mut last_address = None;
    let mut same_address = false;
    let mut both_direct = false;
    let mut was_stuck = false;
    loop {
        ticker.tick().await;
        turn = turn.wrapping_add(1);
        let now = Instant::now();
        let calm_turn = turn % CALM == 1;
        if link.silent(shared.now_us()) > shared.timing.dead {
            link.close(code::SILENT, Down::Failed(LinkFailure::Silent));
            return;
        }

        let mut moved = false;
        if calm_turn {
            let stats = link.conn.stats();
            let mut numbers = link.numbers.lock().unwrap();
            let paths = link.conn.paths();
            numbers.spare = paths.iter().any(|p| !p.is_selected());
            if let Some(path) = paths.iter().find(|p| p.is_selected()) {
                let before = (numbers.relayed, numbers.nearby);
                numbers.relayed = path.is_relay();
                numbers.nearby = match path.remote_addr() {
                    TransportAddr::Ip(at) => is_nearby(at.ip(), &shared.endpoint),
                    _ => false,
                };
                both_direct = !numbers.relayed && before == (false, numbers.nearby);
                numbers.rtt = Some(path.rtt());
                let id = Some(path.id());
                moved = path_now
                    .replace(path.id())
                    .is_some_and(|old| Some(old) != id);
                let at = Some(path.remote_addr().clone());
                same_address = last_address == at;
                last_address = at;
            }
            let sent = stats.sent_packets.saturating_sub(packets.0);
            let lost = stats.lost_packets.saturating_sub(packets.1);
            packets = (stats.sent_packets, stats.lost_packets);
            // Com poucos pacotes, um só perdido pareceria muito.
            numbers.path_loss = if sent >= 20 {
                lost as f64 / sent as f64
            } else {
                0.0
            };
        }
        if calm_turn {
            let now = link.numbers();
            let next = (now.relayed, now.nearby);
            // O iroh refaz o mesmo caminho de minuto em minuto: só conta quando muda de verdade.
            if now.rtt.is_some() && route.replace(next) != Some(next) {
                tracing::info!(
                    com = %short_id(&link.who),
                    por = match next {
                        (true, _) => "servidor de reserva",
                        (_, true) => "rede de casa",
                        _ => "direto",
                    },
                    ms = now.rtt.map(|rtt| rtt.as_millis() as u64),
                    segundos = since.elapsed().as_secs(),
                    "por onde passa a conversa"
                );
            }
        }
        if moved {
            tracing::debug!(com = %short_id(&link.who), mesmo_endereco = same_address, continua_direto = both_direct, "o caminho mudou");
            // O endereço dela pode ser o mesmo e o nosso não, como do Wi-Fi pro 4G: a banda fica, mas a
            // fila é medida do zero. Um caminho mais longo pareceria uma fila por minutos.
            link.new_path(shared.now_us(), both_direct || same_address);
        }

        // Fora da trava da banda: quem pede quadro-chave pega as duas na outra ordem.
        let others = shared.others_get_video(&link);
        link.band.lock().unwrap().share(others);
        let stuck = link.is_stuck();
        if was_stuck && !stuck {
            shared.ask_keys();
        }
        was_stuck = stuck;

        for track in VIDEO {
            let late = link.lanes[track as usize]
                .state
                .lock()
                .unwrap()
                .is_late(now, stuck);
            if late {
                tracing::debug!(para = %short_id(&link.who), ?track, "vídeo atrasado, largando o grupo");
                link.cut(track);
                let rtt = link.numbers().rtt.unwrap_or(TICK);
                link.band.lock().unwrap().late(now, rtt);
                shared.ask_keys();
            }
            let theirs = *link.theirs.lock().unwrap();
            let on = match track {
                VideoTrack::Camera => theirs.camera,
                VideoTrack::Screen => theirs.screen,
            };
            let ask = on.is_some()
                && link.video_in[track as usize]
                    .lock()
                    .unwrap()
                    .should_ask(now);
            if ask {
                link.say(|speech| speech.need_key[track as usize] = true);
            }
        }

        if calm_turn || link.receives_video() {
            let receiving = link.receiving(calm_turn);
            link.say(|speech| speech.receiving = Some(receiving));
        }
    }
}

impl Link {
    fn receiving(&self, count_loss: bool) -> Receiving {
        if count_loss {
            let losses = [&self.sound_in[0], &self.sound_in[1]]
                .map(|sound| sound.lock().unwrap().loss.take());
            // A voz fala mais alto; sem ela, vale o som da tela.
            self.numbers.lock().unwrap().loss_in = losses[0].or(losses[1]);
        }
        let last = |track: usize| self.video_in[track].lock().unwrap().last();
        let loss = self.numbers().loss_in.unwrap_or(0.0);
        Receiving {
            lost: (loss * 1_000.0) as u16,
            camera: last(0),
            screen: last(1),
        }
    }
}

/// O endereço é da rede de casa? O IPv6 de casa também vale na internet: aí conta se começa
/// igual a um deste PC.
fn is_nearby(ip: IpAddr, endpoint: &Endpoint) -> bool {
    match ip.to_canonical() {
        IpAddr::V6(theirs) if !is_private(theirs.into()) => {
            let net = |ip: Ipv6Addr| ip.octets()[..8].to_vec();
            endpoint
                .addr()
                .ip_addrs()
                .any(|mine| matches!(mine.ip(), IpAddr::V6(mine) if net(mine) == net(theirs)))
        }
        ip => is_private(ip),
    }
}

/// Os endereços públicos que este PC conhece de si mesmo.
pub(super) fn public_addresses(endpoint: &Endpoint) -> Vec<IpAddr> {
    let addr = endpoint.addr();
    let public = addr.ip_addrs().map(|at| at.ip().to_canonical());
    public.filter(|ip| !is_private(*ip)).collect()
}

/// Por onde os outros podem achar este PC pela internet, com a porta.
pub(super) fn doors(endpoint: &Endpoint) -> Vec<SocketAddr> {
    let addr = endpoint.addr();
    let doors = addr.ip_addrs().filter(|at| is_outside(at.ip()));
    doors.copied().take(MAX_DOORS).collect()
}

/// Nos testes, a internet é este PC.
fn is_outside(ip: IpAddr) -> bool {
    cfg!(test) || !is_private(ip.to_canonical())
}

fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_endereco_de_casa_e_da_mesma_rede() {
        for (ip, home) in [
            ("192.168.0.7", true),
            ("10.1.2.3", true),
            ("172.20.0.1", true),
            ("169.254.1.1", true),
            ("fe80::1", true),
            ("fd12::1", true),
            ("172.40.0.1", false),
            ("100.64.0.1", false),
            ("200.150.10.1", false),
            ("2804:14d::1", false),
        ] {
            assert_eq!(is_private(ip.parse().unwrap()), home, "{ip}");
        }
    }
}
