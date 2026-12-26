//! A rede. Só este arquivo conhece o `jambo-core`: o resto do programa fala com `Net`, e o que
//! chega de fora sai pelo `Ear`.
//!
//! Os comandos do núcleo vão um depois do outro, numa tarefa só. A mídia não espera nada e pode
//! ser chamada de qualquer thread.

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        Arc, Mutex, MutexGuard, PoisonError, RwLock,
    },
    time::Duration,
};

use bytes::Bytes;
use jambo_app::{
    links::{LinkNumbers, LinkPath, VideoNumbers},
    problems::ProblemId,
    Event, Hit, Level, LinkFailure, LinkState, Measure, NodeCmd, NodeReply, PeerState, Sending,
    Sends, SoundOf, Ticket, Video,
};
use jambo_core::{
    media::{
        self, Layer, LinkView, Media, MediaError, MediaEvent, OutFrame, OutSound, SoundTrack,
        Track, VideoTrack,
    },
    CoreEvent, Node, NodeConfig,
};
use jambo_video::Lane;
use tokio::{
    runtime::Handle,
    sync::{
        mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender},
        watch,
    },
    task::JoinHandle,
};

use crate::mail::Mail;

/// Quantas vezes tentar ligar o nó, e a pausa entre elas. As regras esperam 15 s, então tudo
/// precisa caber nisso.
const TRIES: u32 = 3;
const PAUSE: Duration = Duration::from_secs(3);

/// Um comando do núcleo que passou disto não volta mais, e não pode prender os outros. É o
/// mesmo prazo das regras.
const PATIENCE: Duration = Duration::from_secs(20);

/// De quanto em quanto ver quem sumiu das ligações, e em quantas dessas voltas medir.
const LOOK: Duration = Duration::from_millis(250);
const LOOKS: u32 = 4;

pub type Started = (Node, UnboundedReceiver<CoreEvent>);
pub type Starting = Pin<Box<dyn Future<Output = Result<Started, String>> + Send>>;
/// Como ligar o nó. Nos testes, sem internet.
pub type Dial = Arc<dyn Fn(NodeConfig) -> Starting + Send + Sync>;

/// O de verdade.
pub fn internet() -> Dial {
    Arc::new(|config| Box::pin(async move { Node::start(config).await.map_err(|e| e.to_string()) }))
}

/// Rede nenhuma: o app abre, e diz que ela não ligou.
pub fn nowhere() -> Dial {
    Arc::new(|_| Box::pin(async { Err("aberto só pra testar, sem rede".into()) }))
}

/// Um pacote de som que chegou.
pub struct SoundIn {
    pub who: Arc<str>,
    pub of: SoundOf,
    /// Outro número, outra contagem.
    pub epoch: u16,
    pub seq: u32,
    pub time: u64,
    pub last: bool,
    pub data: Bytes,
}

/// Um quadro comprimido que chegou.
pub struct PictureIn {
    pub who: Arc<str>,
    pub kind: Video,
    /// Mudou qualquer um dos dois, mudou o vídeo.
    pub lane: Lane,
    pub epoch: u16,
    pub seq: u32,
    pub time: u64,
    pub key: bool,
    pub data: Bytes,
}

/// O que se mediu de uma pessoa desde a última pergunta.
#[derive(Debug, Default)]
pub struct Arrived {
    pub kbps: u32,
    pub wait_ms: Option<u32>,
    pub voice_db: Option<i32>,
    pub screen_db: Option<i32>,
    pub videos: Vec<VideoNumbers>,
    pub silent_secs: Option<u64>,
}

/// Uma compressão minha, medida desde a última pergunta.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sent {
    pub kind: Video,
    pub lane: Lane,
    pub kbps: u32,
    pub fps: f32,
    pub size: (u32, u32),
}

/// Quem recebe o que vem da rede. Nada aqui pode demorar.
pub trait Ear: Send + Sync {
    fn sound(&self, packet: SoundIn);
    fn picture(&self, frame: PictureIn);
    /// A pessoa contou o que está mandando.
    fn sending(&self, who: &str, sending: Sending);
    /// A ligação com ela caiu, e pode voltar.
    fn down(&self, who: &str);
    /// Ela não está mais no canal.
    fn gone(&self, who: &str);
    /// Alguém precisa de um quadro-chave desta versão.
    fn needs_key(&self, kind: Video, lane: Lane);
    /// Uma vez por segundo pra cada pessoa.
    fn arrived(&self, who: &str) -> Arrived;
    /// Uma vez por segundo.
    fn sent(&self) -> Vec<Sent>;
}

/// A última medida de uma pessoa, pro registro de desempenho.
#[derive(Debug, Clone)]
pub struct Row {
    pub id: String,
    pub state: LinkState,
    pub measure: Measure,
    pub numbers: LinkNumbers,
}

enum Order {
    Start,
    Node { ticket: Ticket, cmd: NodeCmd },
    Close(std::sync::mpsc::Sender<()>),
}

/// O que uma pessoa contou. As regras só ouvem depois de saber que a ligação está de pé, e um
/// aviso pode ganhar do outro: por isso fica guardado, e vai de novo quando ela sobe.
#[derive(Default)]
struct Told {
    state: Option<PeerState>,
    sending: Option<Sending>,
}

/// O que os bytes de som somaram desde a última medida.
#[derive(Default)]
struct SoundOut {
    voice: AtomicU64,
    screen: AtomicU64,
}

struct Inner {
    mail: Mail,
    dial: Dial,
    data_dir: PathBuf,
    orders: UnboundedSender<Order>,
    closing: watch::Sender<bool>,
    ear: RwLock<Option<Arc<dyn Ear>>>,
    media: RwLock<Option<Media>>,
    peers: Mutex<HashMap<Arc<str>, Told>>,
    sends: Mutex<HashMap<String, Sends>>,
    rows: Mutex<Vec<Row>>,
    sound: SoundOut,
    /// Já avisei que um quadro, ou um som, não coube na rede.
    refused: AtomicBool,
    refused_sound: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone)]
pub struct Net(Arc<Inner>);

impl Net {
    /// Ainda sem ligar nada: isso é no [`start`](Self::start).
    pub fn new(runtime: &Handle, data_dir: PathBuf, dial: Dial, mail: Mail) -> Self {
        let (orders, inbox) = unbounded_channel();
        let inner = Arc::new(Inner {
            mail,
            dial,
            data_dir,
            orders,
            closing: watch::Sender::new(false),
            ear: RwLock::new(None),
            media: RwLock::new(None),
            peers: Mutex::default(),
            sends: Mutex::default(),
            rows: Mutex::default(),
            sound: SoundOut::default(),
            refused: AtomicBool::new(false),
            refused_sound: AtomicBool::new(false),
        });
        // Quem segura o `Inner` é o programa: soltando ele, a tarefa acaba.
        runtime.spawn(serve(Arc::downgrade(&inner), inbox));
        Self(inner)
    }

    /// Diz quem recebe o que chega. Uma vez só, antes do primeiro `start`.
    pub fn connect(&self, ear: Arc<dyn Ear>) {
        self.0.set_ear(Some(ear));
    }

    /// Liga o nó, ou liga de novo. Responde `NodeReady` ou `NodeFailed`.
    pub fn start(&self) {
        let _ = self.0.orders.send(Order::Start);
    }

    pub fn node(&self, ticket: Ticket, cmd: NodeCmd) {
        let _ = self.0.orders.send(Order::Node { ticket, cmd });
    }

    /// Depois do que já foi pedido, avisa o grupo e fecha a rede. Espera até `limit`.
    pub fn close(&self, limit: Duration) {
        let (done, wait) = std::sync::mpsc::channel();
        self.0.closing.send_replace(true);
        let _ = self.0.orders.send(Order::Close(done));
        if wait.recv_timeout(limit).is_err() {
            tracing::warn!("a rede não fechou a tempo");
        }
    }

    fn media(&self) -> Option<Media> {
        self.0.media()
    }

    pub fn reconnect(&self, who: &str) {
        self.with(|media| media.retry(who));
    }

    pub fn toss(&self, hit: &Hit) {
        let hit = media::Hit {
            at: hit.at.clone(),
            on: track(hit.kind),
            x: hit.x,
            y: hit.y,
        };
        self.with(|media| media.toss_jambo(&hit));
    }

    /// O que eu conto pra essa pessoa. `talking` e `viewing` são os mesmos pra todas.
    pub fn tell(&self, to: &str, state: &PeerState) {
        self.with(|media| {
            // Os pedidos de vídeo primeiro: nada do resto pode impedir que eles saiam.
            media.watch(to, VideoTrack::Camera, state.wants_cam)?;
            media.watch(to, VideoTrack::Screen, state.wants_screen)?;
            media.set_activity(state.talking, &state.viewing)
        });
    }

    pub fn send(&self, to: &str, sends: Sends) {
        lock(&self.0.sends).insert(to.into(), sends);
        self.with(|media| {
            media.serve(to, VideoTrack::Camera, layer(sends.cam))?;
            media.serve(to, VideoTrack::Screen, layer(sends.screen))?;
            media.serve_sound(to, sends.screen_sound)
        });
    }

    /// Só falha com quem acabou de sair, e aí o `LinkGone` já está a caminho.
    fn with(&self, what: impl FnOnce(&Media) -> Result<(), MediaError>) {
        if let Some(Err(err)) = self.media().as_ref().map(what) {
            tracing::debug!("a mídia não aceitou: {err}");
        }
    }

    /// Liga ou desliga uma trilha minha. Ligar de novo recomeça a contagem dela.
    pub fn video_track(&self, kind: Video, on: bool) {
        self.switch(Track::Video(track(kind)), on);
    }

    pub fn screen_sound_track(&self, on: bool) {
        self.switch(Track::Sound(SoundTrack::Screen), on);
    }

    fn switch(&self, track: Track, on: bool) {
        if let Some(media) = self.media() {
            if on {
                media.start(track);
            } else {
                media.stop(track);
            }
        }
    }

    /// Um pacote de som meu. `level` é a altura dele, em dB.
    pub fn sound(&self, of: SoundOf, time: u64, level: f32, last: bool, data: &[u8]) {
        let (track, count) = match of {
            SoundOf::Voice => (SoundTrack::Voice, &self.0.sound.voice),
            SoundOf::Screen => (SoundTrack::Screen, &self.0.sound.screen),
        };
        let packet = OutSound {
            time_us: time,
            level_db: level,
            last,
            data,
        };
        let Some(media) = self.media() else {
            return;
        };
        match media.send_sound(track, packet) {
            Ok(()) => {
                count.fetch_add(data.len() as u64, Relaxed);
                self.0.refused_sound.store(false, Relaxed);
            }
            Err(MediaError::TrackOff | MediaError::NotHere) => {}
            Err(err @ (MediaError::TooBig { .. } | MediaError::OutOfLimits)) => {
                if !self.0.refused_sound.swap(true, Relaxed) {
                    tracing::error!("um som meu não coube na rede: {err}");
                    self.0.mail.event(Event::Problem(ProblemId::MediaOut));
                }
            }
        }
    }

    /// Um quadro meu, já comprimido.
    pub fn picture(&self, kind: Video, lane: Lane, time: u64, key: bool, data: Vec<u8>) {
        let Some(media) = self.media() else {
            return;
        };
        let frame = OutFrame {
            time_us: time,
            key,
            data: data.into(),
        };
        let layer = match lane {
            Lane::Good => Layer::Good,
            Lane::Light => Layer::Light,
        };
        match media.send_video(track(kind), layer, frame) {
            Ok(_) => self.0.refused.store(false, Relaxed),
            // Fechando a captura, ou ninguém no canal.
            Err(MediaError::TrackOff | MediaError::NotHere) => {}
            Err(err @ (MediaError::TooBig { .. } | MediaError::OutOfLimits)) => {
                if !self.0.refused.swap(true, Relaxed) {
                    tracing::warn!("um quadro meu não coube na rede: {err}");
                    self.0.mail.event(Event::Problem(ProblemId::MediaOut));
                }
            }
        }
    }

    /// A imagem dessa pessoa parou aqui até vir um quadro-chave.
    pub fn ask_key(&self, who: &str, kind: Video) {
        self.with(|media| media.ask_keyframe(who, track(kind)));
    }

    /// Ela mandou algo que não é vídeo.
    pub fn report_bad(&self, who: &str) {
        self.with(|media| media.report_bad(who));
    }

    /// As últimas medidas, uma linha por pessoa.
    pub fn rows(&self) -> Vec<Row> {
        lock(&self.0.rows).clone()
    }
}

/// O fim de um id: dá pra seguir a mesma pessoa num registro, e não pra saber quem é.
pub fn short(id: &str) -> &str {
    let at = id.char_indices().rev().nth(3).map_or(0, |(at, _)| at);
    &id[at..]
}

fn track(kind: Video) -> VideoTrack {
    match kind {
        Video::Cam => VideoTrack::Camera,
        Video::Screen => VideoTrack::Screen,
    }
}

fn kind(track: VideoTrack) -> Video {
    match track {
        VideoTrack::Camera => Video::Cam,
        VideoTrack::Screen => Video::Screen,
    }
}

fn layer(level: Level) -> Option<Layer> {
    match level {
        Level::Off => None,
        Level::Light => Some(Layer::Light),
        Level::Good => Some(Layer::Good),
    }
}

fn lane(layer: Layer) -> Lane {
    match layer {
        Layer::Good => Lane::Good,
        Layer::Light => Lane::Light,
    }
}

fn state(state: media::LinkState) -> LinkState {
    use media::LinkFailure as Why;
    match state {
        media::LinkState::Connecting => LinkState::Connecting,
        media::LinkState::Direct => LinkState::Direct,
        media::LinkState::Relayed => LinkState::Relayed,
        media::LinkState::Reconnecting => LinkState::Reconnecting,
        media::LinkState::NeedsUpdate => LinkState::NeedsUpdate,
        media::LinkState::MineIsOld => LinkState::MineIsOld,
        media::LinkState::Failed(why) => LinkState::Failed(match why {
            // Foi a pessoa que pediu: não é uma falha.
            Why::Retried => return LinkState::Reconnecting,
            Why::Unreachable => LinkFailure::Unreachable,
            Why::NotSeen => LinkFailure::NotSeen,
            Why::Silent => LinkFailure::Silent,
            Why::BadData => LinkFailure::BadData,
            Why::Refused => LinkFailure::Refused,
            Why::ClosedThere => LinkFailure::ClosedThere,
            Why::OpenElsewhere => LinkFailure::OpenElsewhere,
        }),
    }
}

/// O nó ligado e as tarefas que ouvem ele.
struct Plugged {
    node: Node,
    tasks: Vec<JoinHandle<()>>,
}

impl Plugged {
    async fn close(self, net: Option<&Inner>) {
        self.tasks.iter().for_each(|task| task.abort());
        if let Some(net) = net {
            net.unplug();
        }
        self.node.shutdown().await;
    }
}

async fn serve(net: std::sync::Weak<Inner>, mut orders: UnboundedReceiver<Order>) {
    let mut plugged: Option<Plugged> = None;
    while let Some(order) = orders.recv().await {
        let Some(net) = net.upgrade() else {
            break;
        };
        match order {
            Order::Start => {
                if let Some(old) = plugged.take() {
                    old.close(Some(&net)).await;
                }
                plugged = net.start().await;
            }
            Order::Node { ticket, cmd } => {
                let node = plugged.as_ref().map(|p| &p.node);
                let result = match node {
                    Some(node) => {
                        let done = tokio::time::timeout(PATIENCE, run(node, cmd)).await;
                        done.unwrap_or_else(|_| Err("a parte de rede não respondeu".into()))
                    }
                    None => Err("a parte de rede não está ligada".into()),
                };
                net.mail.event(Event::NodeDone { ticket, result });
            }
            Order::Close(done) => {
                if let Some(old) = plugged.take() {
                    old.close(Some(&net)).await;
                }
                // Quem ouve segura a rede, e a rede segura quem ouve: solta aqui.
                net.set_ear(None);
                let _ = done.send(());
            }
        }
    }
    if let Some(old) = plugged {
        old.close(None).await;
    }
}

async fn run(node: &Node, cmd: NodeCmd) -> Result<NodeReply, String> {
    let done = |()| NodeReply::Done;
    let result = match cmd {
        NodeCmd::Join(channel) => node.join_channel(channel).await.map(done),
        NodeCmd::Leave => {
            node.leave_channel().await;
            Ok(NodeReply::Done)
        }
        NodeCmd::Media { mic, cam, screen } => {
            node.set_media(mic, cam, screen).await;
            Ok(NodeReply::Done)
        }
        NodeCmd::SetCode(code) => node.set_group_code(code).await.map(NodeReply::Profile),
        NodeCmd::ForgetGroup(code) => node.forget_group(code).await.map(NodeReply::Profile),
        NodeCmd::SaveProfile {
            name,
            avatar,
            banner,
            motion,
        } => {
            let saved = node.save_whole_profile(name, avatar, banner, motion).await;
            saved.map(NodeReply::Profile)
        }
        NodeCmd::SetSound { which, data } => node.set_group_sound(which, data).await.map(done),
        NodeCmd::CreateChannel(name) => node.create_channel(name).await.map(NodeReply::Channel),
        NodeCmd::RenameChannel { id, name } => node.rename_channel(id, name).await.map(done),
        NodeCmd::DeleteChannel(id) => node.delete_channel(id).await.map(done),
        NodeCmd::RenameGroup(name) => node.rename_group(name).await.map(done),
        NodeCmd::Recheck => {
            node.recheck();
            Ok(NodeReply::Done)
        }
        NodeCmd::TellRelease(release) => {
            node.tell_release(release).await;
            Ok(NodeReply::Done)
        }
    };
    result.map_err(|e| e.to_string())
}

impl Inner {
    fn media(&self) -> Option<Media> {
        let media = self.media.read().unwrap_or_else(PoisonError::into_inner);
        media.clone()
    }

    fn set_media(&self, new: Option<Media>) {
        *self.media.write().unwrap_or_else(PoisonError::into_inner) = new;
    }

    fn ear(&self) -> Option<Arc<dyn Ear>> {
        let ear = self.ear.read().unwrap_or_else(PoisonError::into_inner);
        ear.clone()
    }

    fn set_ear(&self, new: Option<Arc<dyn Ear>>) {
        *self.ear.write().unwrap_or_else(PoisonError::into_inner) = new;
    }

    fn is_closing(&self) -> bool {
        *self.closing.borrow()
    }

    async fn start(self: &Arc<Self>) -> Option<Plugged> {
        let mut closing = self.closing.subscribe();
        let mut tries = 1;
        let (node, events) = loop {
            let started = tokio::select! {
                started = (self.dial)(NodeConfig::new(&self.data_dir)) => started,
                _ = closing.wait_for(|closing| *closing) => return None,
            };
            match started {
                Ok(started) => break started,
                Err(err) if tries < TRIES => {
                    tracing::warn!("não consegui ligar, tentando de novo: {err}");
                    tries += 1;
                    tokio::select! {
                        () = tokio::time::sleep(PAUSE) => {}
                        _ = closing.wait_for(|closing| *closing) => return None,
                    }
                }
                Err(err) => {
                    tracing::error!("não consegui ligar: {err}");
                    self.mail.event(Event::NodeFailed(err));
                    return None;
                }
            }
        };
        Some(self.plug(node, events))
    }

    fn plug(self: &Arc<Self>, node: Node, events: UnboundedReceiver<CoreEvent>) -> Plugged {
        let media = node.media().clone();
        let news = media.enable();
        // A voz fica sempre ligada: no mudo, é o som que não manda pacote nenhum.
        media.start(Track::Sound(SoundTrack::Voice));
        self.set_media(Some(media.clone()));
        self.mail.event(Event::NodeReady {
            profile: node.profile(),
            group: node.group(),
            members: node.members(),
            report: node.report(),
        });
        let mut tasks = vec![
            tokio::spawn(pass_on(self.clone(), events)),
            tokio::spawn(follow(self.clone(), node.clone(), news)),
        ];
        if let Some(ear) = self.ear() {
            tasks.push(tokio::spawn(hear(media.clone(), ear.clone())));
            tasks.push(tokio::spawn(see(media, ear.clone())));
        }
        Plugged { node, tasks }
    }

    fn unplug(&self) {
        self.set_media(None);
        lock(&self.sends).clear();
        lock(&self.rows).clear();
        let people: Vec<_> = lock(&self.peers).drain().map(|(who, _)| who).collect();
        if let Some(ear) = self.ear() {
            people.iter().for_each(|who| ear.gone(who));
        }
    }

    fn heard(&self, event: MediaEvent) {
        let ear = self.ear();
        match event {
            // O `Link` diz o mesmo, com o caminho.
            MediaEvent::Up { .. } => {}
            MediaEvent::Down { who, .. } => {
                lock(&self.peers).remove(&who);
                if let Some(ear) = &ear {
                    ear.down(&who);
                }
            }
            MediaEvent::Link(view) => {
                let id = view.who.to_string();
                self.mail.event(Event::Link {
                    id: id.clone(),
                    state: state(view.state),
                    attempts: view.attempts,
                });
                let peers = lock(&self.peers);
                let Some(told) = peers.get(&view.who).filter(|_| view.state.is_up()) else {
                    return;
                };
                if let Some(sending) = told.sending {
                    let id = id.clone();
                    self.mail.event(Event::Sending { id, sending });
                }
                if let Some(state) = told.state.clone() {
                    self.mail.event(Event::Peer { id, state });
                }
            }
            MediaEvent::OpenTwice { who } => self.mail.event(Event::OpenTwice(who.to_string())),
            MediaEvent::Sending { who, sending } => {
                let sending = Sending {
                    cam: sending.camera,
                    screen: sending.screen,
                    screen_sound: sending.screen_sound,
                };
                let id = who.to_string();
                lock(&self.peers).entry(who.clone()).or_default().sending = Some(sending);
                self.mail.event(Event::Sending { id, sending });
                if let Some(ear) = &ear {
                    ear.sending(&who, sending);
                }
            }
            MediaEvent::Wants {
                who,
                camera,
                screen,
            } => self.peer(who, |peer| {
                (peer.wants_cam, peer.wants_screen) = (camera, screen);
            }),
            MediaEvent::Activity {
                who,
                talking,
                viewing,
            } => self.peer(who, |peer| {
                (peer.talking, peer.viewing) = (talking, viewing);
            }),
            MediaEvent::Jambo { who, hit } => self.mail.event(Event::Jambo {
                from: who.to_string(),
                hit: Hit {
                    at: hit.at,
                    kind: kind(hit.on),
                    x: hit.x,
                    y: hit.y,
                },
            }),
            MediaEvent::NeedKeyframe { track, layer } => {
                if let Some(ear) = &ear {
                    ear.needs_key(kind(track), lane(layer));
                }
            }
        }
    }

    /// O core conta em dois pedaços o que as regras querem inteiro.
    fn peer(&self, who: Arc<str>, change: impl FnOnce(&mut PeerState)) {
        let state = {
            let mut peers = lock(&self.peers);
            let told = peers.entry(who.clone()).or_default();
            let peer = told.state.get_or_insert_default();
            change(peer);
            peer.clone()
        };
        let id = who.to_string();
        self.mail.event(Event::Peer { id, state });
    }

    fn gone(&self, who: &Arc<str>) {
        lock(&self.peers).remove(who);
        lock(&self.sends).remove(&**who);
        lock(&self.rows).retain(|row| row.id != **who);
        if let Some(ear) = self.ear() {
            ear.gone(who);
        }
        self.mail.event(Event::LinkGone(who.to_string()));
    }

    /// Uma vez por segundo.
    fn measure(&self, links: &[LinkView]) {
        let Some(ear) = self.ear() else {
            return;
        };
        let sent = ear.sent();
        let kbps = |bytes: &AtomicU64| (bytes.swap(0, Relaxed) * 8 / 1000) as u32;
        let (voice, screen_sound) = (kbps(&self.sound.voice), kbps(&self.sound.screen));
        let mut rows = Vec::new();
        for link in links {
            let id = link.who.to_string();
            if !link.state.is_up() {
                // Sem nada pra medir, mas é o que mais interessa no registro da chamada.
                rows.push(Row {
                    id,
                    state: state(link.state),
                    measure: Measure::default(),
                    numbers: LinkNumbers::default(),
                });
                continue;
            }
            let arrived = ear.arrived(&link.who);
            let ms = |ms: Option<u32>| ms.map(|ms| ms as f32);
            let measure = Measure {
                up_bps: link.bandwidth_bps,
                up_floor: link.bandwidth_is_floor,
                rtt_ms: ms(link.rtt_ms),
                queue_ms: ms(link.queue_ms),
                loss: link.loss_out,
                loss_in: link.loss_in,
                silent_secs: arrived.silent_secs,
            };
            let sends = lock(&self.sends).get(&*link.who).copied();
            let sends = sends.unwrap_or_default();
            let outgoing = served(sends, &sent);
            let videos: u32 = outgoing.iter().filter_map(|v| v.kbps).sum();
            let extra = if sends.screen_sound { screen_sound } else { 0 };
            let numbers = LinkNumbers {
                path: Some(match link.state {
                    media::LinkState::Relayed => LinkPath::Relay,
                    _ if link.same_network => LinkPath::SameNetwork,
                    _ => LinkPath::Direct,
                }),
                down_kbps: Some(arrived.kbps),
                up_kbps: Some(voice + extra + videos),
                jitter_ms: link.jitter_ms,
                wait_ms: arrived.wait_ms,
                voice_db: arrived.voice_db,
                screen_db: arrived.screen_db,
                incoming: arrived.videos,
                outgoing,
            };
            rows.push(Row {
                id: id.clone(),
                state: state(link.state),
                measure,
                numbers: numbers.clone(),
            });
            self.mail.event(Event::Measure {
                id,
                measure,
                numbers,
            });
        }
        *lock(&self.rows) = rows;
    }
}

/// Das minhas compressões, as que essa pessoa recebe.
fn served(sends: Sends, sent: &[Sent]) -> Vec<VideoNumbers> {
    let videos = [(Video::Cam, sends.cam), (Video::Screen, sends.screen)];
    let found = videos.into_iter().filter_map(|(kind, level)| {
        let wanted = lane(layer(level)?);
        let sent = sent.iter().find(|s| s.kind == kind && s.lane == wanted)?;
        Some(VideoNumbers {
            screen: kind == Video::Screen,
            kbps: Some(sent.kbps),
            fps: Some(sent.fps),
            size: Some(sent.size),
            frozen_secs: 0.0,
            // Quem sabe são as regras.
            limited: None,
        })
    });
    found.collect()
}

async fn pass_on(net: Arc<Inner>, mut events: UnboundedReceiver<CoreEvent>) {
    while let Some(event) = events.recv().await {
        net.mail.event(Event::Core(event));
    }
    if !net.is_closing() {
        let why = "A parte de rede do app parou";
        net.mail.event(Event::NodeFailed(why.into()));
    }
}

async fn follow(net: Arc<Inner>, node: Node, mut news: UnboundedReceiver<MediaEvent>) {
    let media = node.media().clone();
    // Começa sem saber: o aviso de antes de a rede reabrir também precisa sair.
    let mut twice = None;
    let mut known: HashSet<Arc<str>> = HashSet::new();
    let mut clock = tokio::time::interval(LOOK);
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut looks = 0;
    loop {
        tokio::select! {
            event = news.recv() => match event {
                Some(event) => net.heard(event),
                None => break,
            },
            _ = clock.tick() => {
                looks += 1;
                if looks % LOOKS == 0 {
                    net.measure(&media.links());
                    let now = node.is_open_elsewhere();
                    if twice.replace(now) != Some(now) {
                        let id = ProblemId::SelfTwice;
                        net.mail.event(if now { Event::Problem(id) } else { Event::Solved(id) });
                    }
                }
            }
        }
        let now: HashSet<Arc<str>> = media.links().into_iter().map(|link| link.who).collect();
        for who in known.difference(&now) {
            net.gone(who);
        }
        known = now;
    }
}

async fn hear(media: Media, ear: Arc<dyn Ear>) {
    let mut sound = media.sound();
    while let Some(packet) = sound.next().await {
        ear.sound(SoundIn {
            who: packet.who,
            of: match packet.track {
                SoundTrack::Voice => SoundOf::Voice,
                SoundTrack::Screen => SoundOf::Screen,
            },
            epoch: packet.epoch,
            seq: packet.seq,
            time: packet.time_us,
            last: packet.last,
            data: packet.data,
        });
    }
}

async fn see(media: Media, ear: Arc<dyn Ear>) {
    let mut video = media.video();
    while let Some(frame) = video.next().await {
        ear.picture(PictureIn {
            who: frame.who,
            kind: kind(frame.track),
            lane: lane(frame.layer),
            epoch: frame.epoch,
            seq: frame.seq,
            time: frame.time_us,
            key: frame.key,
            data: frame.data,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_pessoa_conta_so_a_versao_que_recebe() {
        let sent = |lane, kbps| Sent {
            kind: Video::Cam,
            lane,
            kbps,
            fps: 30.0,
            size: (1280, 720),
        };
        let sent = [sent(Lane::Good, 2_000), sent(Lane::Light, 300)];
        let sends = |cam| Sends {
            cam,
            screen: Level::Good, // Não há tela: não conta.
            screen_sound: false,
        };
        assert!(served(sends(Level::Off), &sent).is_empty());
        let good = served(sends(Level::Good), &sent);
        assert_eq!((good.len(), good[0].kbps), (1, Some(2_000)));
        assert_eq!(good[0].limited, None);
        let light = served(sends(Level::Light), &sent);
        assert_eq!(light[0].kbps, Some(300));
    }

    #[test]
    fn refazer_a_pedido_nao_e_falha() {
        let retried = media::LinkState::Failed(media::LinkFailure::Retried);
        assert_eq!(state(retried), LinkState::Reconnecting);
    }
}
