//! A sua câmera e a sua tela: abre, comprime e manda pra rede, mostra no seu quadro e conta
//! pras regras o que houve.
//!
//! Cada captura tem o número do pedido que a abriu. Os pedidos passam por uma thread só, na
//! ordem; o que demora (soltar uma captura, esperar uma câmera) fica fora dela.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
    },
    time::{Duration, Instant},
};

use jambo_app::{
    settings::Device, CaptureError, Encoding, Event, Pause, Silence, SoundOf, Source as Listed,
    Ticket, Video,
};
use jambo_media::{
    call::Sound,
    screen::{ScreenError, ScreenSound, Shared},
};
use jambo_ui::{Answer, Photo, VideoSlot};
use jambo_video::{
    h264, Broadcast, Delivery, Engine, Gpu, Graphics, Lane, LaneSettings, Next, Packet, Preview,
    Size, Source, Target, VideoError,
};

use crate::{
    jobs::{aside, drop_aside, Queue},
    mail::{Mail, Note},
    net::{Net, Sent},
    picture::{show, Card},
};

/// Como você se vê.
const MINE: Preview = Preview {
    max: Size::new(1280, 720),
    fps: 30,
    delivery: Delivery::Memory,
};

const THUMB: Size = Size::new(320, 180);

/// Quanto esperar o som da tela depois que a imagem já abriu.
const SOUND_PATIENCE: Duration = Duration::from_secs(5);

/// Quanto esperar a mesma câmera ser solta pela captura de antes.
const CAMERA_PATIENCE: Duration = Duration::from_secs(20);

/// Esperando a fonte menos que isto do tempo, a thread passou o resto comprimindo: a fonte
/// tinha mais quadros do que deu pra pegar.
const BUSY: f32 = 0.05;

/// Nenhuma captura alimenta essa trilha.
const NOBODY: u64 = u64::MAX;

const LANES: [Lane; 2] = [Lane::Good, Lane::Light];

/// Uma tela ou janela que dá pra compartilhar.
#[derive(Debug, Clone)]
pub struct Sight {
    pub name: String,
    pub target: Target,
}

/// De onde vêm as imagens: o Windows, ou o que os testes inventarem.
pub trait Eyes: Send + Sync {
    /// Só o id e o nome, sem ligar nenhuma. Pode demorar.
    fn cameras(&self) -> Result<Vec<Device>, String>;
    fn camera(&self, id: Option<String>) -> Box<dyn Source>;
    fn sights(&self) -> Result<Vec<Sight>, String>;
    fn screen(&self, target: Target) -> Box<dyn Source>;
    /// Uma miniatura, se dá pra tirar sem ninguém notar.
    fn thumbnail(&self, graphics: &Graphics, target: Target) -> Option<Photo>;
}

/// Os de verdade.
pub struct WindowsEyes;

impl Eyes for WindowsEyes {
    fn cameras(&self) -> Result<Vec<Device>, String> {
        let found = jambo_video::cameras().map_err(|e| e.to_string())?;
        let found = found.into_iter().map(|c| Device {
            id: c.id,
            name: c.name,
        });
        Ok(found.collect())
    }

    fn camera(&self, id: Option<String>) -> Box<dyn Source> {
        Box::new(jambo_video::CameraSource::new(id))
    }

    fn sights(&self) -> Result<Vec<Sight>, String> {
        if !jambo_video::can_capture() {
            return Err("este Windows não deixa capturar a tela".into());
        }
        let monitors = jambo_video::monitors();
        let several = monitors.len() > 1;
        let mut found: Vec<_> = (1..)
            .zip(monitors)
            .map(|(number, monitor)| Sight {
                name: match (several, monitor.primary) {
                    (false, _) => "Tela inteira".into(),
                    (true, true) => format!("Tela {number} (principal)"),
                    (true, false) => format!("Tela {number}"),
                },
                target: monitor.target,
            })
            .collect();
        let windows = jambo_video::windows();
        found.extend(windows.into_iter().map(|window| Sight {
            name: match window.minimized {
                true => format!("{} (minimizada)", window.title),
                false => window.title,
            },
            target: window.target,
        }));
        Ok(found)
    }

    fn screen(&self, target: Target) -> Box<dyn Source> {
        Box::new(jambo_video::ScreenSource::new(target, true))
    }

    fn thumbnail(&self, graphics: &Graphics, target: Target) -> Option<Photo> {
        // No Windows 10, uma borda amarela piscaria em cada janela.
        if !jambo_video::can_hide_border() {
            return None;
        }
        let gpu = graphics.current().ok()?;
        let pixels = jambo_video::thumbnail(&gpu, target, THUMB).ok()?;
        let size = pixels.size();
        let mut rgba = pixels.data().to_vec();
        for dot in rgba.as_chunks_mut::<4>().0 {
            dot.swap(0, 2);
            dot[3] = 255;
        }
        Photo::new(size.width, size.height, rgba)
    }
}

/// O número de cada tela da última lista. Um número nunca se repete.
#[derive(Default)]
struct Table {
    next: u64,
    targets: BTreeMap<u64, Target>,
}

/// As câmeras que uma captura segura agora.
#[derive(Default)]
struct Cameras {
    busy: Mutex<BTreeSet<String>>,
    freed: Condvar,
}

struct Pass {
    cameras: Arc<Cameras>,
    id: String,
}

impl Drop for Pass {
    fn drop(&mut self) {
        lock(&self.cameras.busy).remove(&self.id);
        tracing::info!("câmera solta");
        self.cameras.freed.notify_all();
    }
}

struct Inner {
    eyes: Arc<dyn Eyes>,
    graphics: Arc<Graphics>,
    engine: Engine,
    sound: Arc<Sound>,
    net: Net,
    mail: Mail,
    card: Card,
    table: Mutex<Table>,
    cameras: Arc<Cameras>,
    live: Mutex<BTreeMap<Ticket, Arc<Live>>>,
    /// Pedidos que ainda esperam na fila. Só muda com `live` na mão: um pedido está aqui ou lá,
    /// ou a pessoa já desistiu dele.
    waiting: Mutex<BTreeSet<Ticket>>,
    /// Qual captura alimenta a câmera e a tela: na troca, há duas abertas por um instante.
    feeds: [AtomicU64; 2],
    shown: AtomicBool,
}

struct Live {
    number: u64,
    kind: Video,
    camera: Option<String>,
    slot: VideoSlot,
    closed: AtomicBool,
    broadcast: Mutex<Option<Broadcast>>,
    state: Mutex<State>,
}

struct State {
    ticket: Ticket,
    opened: Option<Instant>,
    /// Já respondeu ao pedido.
    announced: bool,
    sound: Sounding,
    lanes: [LaneNow; 2],
    on_card: Option<bool>,
    /// As compressões de agora já deram um segundo de quadros.
    settled: bool,
}

/// O som que vai com a imagem.
enum Sounding {
    Off(Silence),
    Opening,
    /// Guardado só pra continuar ligado.
    On(#[allow(dead_code)] ScreenSound),
}

#[derive(Default)]
struct LaneNow {
    on: bool,
    on_card: Option<bool>,
    size: (u32, u32),
    /// Pros números de Conexões.
    bytes: u64,
    frames: u32,
    /// Pro aviso de quadros por segundo.
    shots: u32,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Os pedidos das regras. Nenhum espera. Só abrir passa por uma fila, que o Windows pode prender
/// por segundos: fechar vale na hora.
pub struct Captures {
    inner: Arc<Inner>,
    cameras: Option<Queue>,
    screens: Option<Queue>,
}

pub struct Parts {
    pub eyes: Arc<dyn Eyes>,
    pub graphics: Arc<Graphics>,
    pub engine: Engine,
    pub sound: Arc<Sound>,
    pub net: Net,
    pub mail: Mail,
    pub card: Card,
}

impl Captures {
    pub fn start(parts: Parts) -> Result<Self, String> {
        let inner = Inner {
            eyes: parts.eyes,
            graphics: parts.graphics,
            engine: parts.engine,
            sound: parts.sound,
            net: parts.net,
            mail: parts.mail,
            card: parts.card,
            table: Mutex::default(),
            cameras: Arc::default(),
            live: Mutex::default(),
            waiting: Mutex::default(),
            feeds: [AtomicU64::new(NOBODY), AtomicU64::new(NOBODY)],
            shown: AtomicBool::new(true),
        };
        Ok(Self {
            inner: Arc::new(inner),
            cameras: Some(Queue::start("cameras")?),
            screens: Some(Queue::start("telas")?),
        })
    }

    fn run(&self, queue: &Option<Queue>, job: impl FnOnce(&Arc<Inner>) + Send + 'static) {
        let inner = self.inner.clone();
        if let Some(queue) = queue {
            queue.run(move || job(&inner));
        }
    }

    pub fn list(&self) {
        self.run(&self.screens, |inner| inner.list());
    }

    pub fn open_camera(&self, ticket: Ticket, device: Option<String>, slot: VideoSlot) {
        self.inner.expect(ticket);
        self.run(&self.cameras, move |inner| {
            inner.open_camera(ticket, device, slot);
        });
    }

    pub fn open_screen(&self, ticket: Ticket, source: u64, sound: bool, slot: VideoSlot) {
        self.inner.expect(ticket);
        self.run(&self.screens, move |inner| {
            inner.open_screen(ticket, source, sound, slot);
        });
    }

    pub fn close(&self, ticket: Ticket) {
        self.inner.close(ticket);
    }

    /// As regras só mandam isto pra uma captura que já abriu.
    pub fn encode(&self, ticket: Ticket, good: Option<Encoding>, light: Option<Encoding>) {
        self.inner.encode(ticket, [good, light]);
    }

    /// Com a janela escondida, ninguém se vê: não gasta com isso.
    pub fn set_shown(&self, shown: bool) {
        self.inner.shown.store(shown, Relaxed);
        for live in lock(&self.inner.live).values() {
            if let Some(broadcast) = &*lock(&live.broadcast) {
                broadcast.set_preview(shown.then_some(MINE));
            }
        }
    }

    /// Desliga tudo, de qualquer thread: é pra quando o app está caindo.
    pub fn stopper(&self) -> impl Fn() + Send + Sync + 'static {
        let inner = Arc::downgrade(&self.inner);
        move || {
            if let Some(inner) = inner.upgrade() {
                inner.close_all();
            }
        }
    }

    /// O som dessa tela parou: solta ele. A imagem continua.
    pub fn silencer(&self) -> impl Fn(Ticket, Silence) + Send + Sync + 'static {
        let inner = Arc::downgrade(&self.inner);
        move |ticket, why| {
            if let Some(inner) = inner.upgrade() {
                inner.silence(ticket, why);
            }
        }
    }

    pub fn reports(&self) -> Reports {
        Reports(self.inner.clone())
    }
}

impl Drop for Captures {
    fn drop(&mut self) {
        self.inner.close_all();
        let queues = [self.cameras.take(), self.screens.take()];
        queues.into_iter().flatten().for_each(Queue::leave);
    }
}

/// O que a rede pergunta das capturas.
pub struct Reports(Arc<Inner>);

impl Reports {
    pub fn needs_key(&self, kind: Video, lane: Lane) {
        let feed = self.0.feed(kind).load(Relaxed);
        for live in lock(&self.0.live).values().filter(|l| l.number == feed) {
            if let Some(broadcast) = &*lock(&live.broadcast) {
                broadcast.request_keyframe(lane);
            }
        }
    }

    /// O que saiu no último segundo.
    pub fn sent(&self) -> Vec<Sent> {
        let mut all = Vec::new();
        for live in lock(&self.0.live).values() {
            if !self.0.is_feeding(live) {
                continue;
            }
            let mut state = lock(&live.state);
            for (lane, now) in LANES.into_iter().zip(&mut state.lanes) {
                let bytes = std::mem::take(&mut now.bytes);
                let frames = std::mem::take(&mut now.frames);
                if now.on {
                    all.push(Sent {
                        kind: live.kind,
                        lane,
                        kbps: (bytes * 8 / 1000) as u32,
                        fps: frames as f32,
                        size: now.size,
                    });
                }
            }
        }
        all
    }
}

impl Inner {
    fn feed(&self, kind: Video) -> &AtomicU64 {
        match kind {
            Video::Cam => &self.feeds[0],
            Video::Screen => &self.feeds[1],
        }
    }

    fn is_feeding(&self, live: &Live) -> bool {
        self.feed(live.kind).load(Relaxed) == live.number
    }

    fn find(&self, ticket: Ticket) -> Option<Arc<Live>> {
        lock(&self.live).get(&ticket).cloned()
    }

    /// Vai abrir assim que a fila chegar nele.
    fn expect(&self, ticket: Ticket) {
        let _live = lock(&self.live);
        lock(&self.waiting).insert(ticket);
    }

    fn is_waiting(&self, ticket: Ticket) -> bool {
        lock(&self.waiting).contains(&ticket)
    }

    fn failed(&self, ticket: Ticket, error: CaptureError) {
        {
            let _live = lock(&self.live);
            lock(&self.waiting).remove(&ticket);
        }
        self.mail.event(Event::CaptureFailed { ticket, error });
    }

    fn list(self: &Arc<Self>) {
        let sights = match self.eyes.sights() {
            Ok(sights) => sights,
            Err(err) => return self.mail.event(Event::Screens(Err(err))),
        };
        let mut table = lock(&self.table);
        table.targets.clear();
        let mut listed = Vec::new();
        for Sight { name, target } in sights {
            let id = table.next;
            table.next += 1;
            table.targets.insert(id, target);
            let is_window = matches!(target, Target::Window(_));
            listed.push(Listed {
                id,
                name,
                is_window,
            });
        }
        let targets: Vec<_> = table.targets.iter().map(|(id, t)| (*id, *t)).collect();
        drop(table);
        self.mail.event(Event::Screens(Ok(listed)));
        // As miniaturas vêm depois, uma por uma. Sem elas a escolha funciona igual.
        let inner = self.clone();
        let _ = aside("miniaturas", move || {
            for (id, target) in targets {
                if !lock(&inner.table).targets.contains_key(&id) {
                    return;
                }
                if let Some(photo) = inner.eyes.thumbnail(&inner.graphics, target) {
                    inner.mail.send(Note::Answer(Answer::Thumb(id, photo)));
                }
            }
        });
    }

    fn open_camera(self: &Arc<Self>, ticket: Ticket, device: Option<String>, slot: VideoSlot) {
        if !self.is_waiting(ticket) {
            return;
        }
        // A padrão é a primeira da lista: precisa do nome dela pra saber se já está aberta.
        let id = match device {
            Some(id) => id,
            None => match self.eyes.cameras() {
                Ok(found) => match found.into_iter().next() {
                    Some(first) => first.id,
                    None => return self.failed(ticket, CaptureError::CameraGone),
                },
                Err(err) => return self.failed(ticket, CaptureError::Other(err)),
            },
        };
        if self.adopt(ticket, &id) {
            return;
        }
        let source = self.eyes.camera(Some(id.clone()));
        let sound = Sounding::Off(Silence::NotAsked);
        self.start(ticket, Video::Cam, Some(id), sound, source, slot);
    }

    /// Trocar pela mesma câmera não abre ela duas vezes: a captura só muda de número.
    fn adopt(&self, ticket: Ticket, id: &str) -> bool {
        let mut all = lock(&self.live);
        // Desistiram da troca: a de antes continua com o número dela.
        if !self.is_waiting(ticket) {
            return false;
        }
        let same = |live: &Live| live.camera.as_deref() == Some(id);
        let old = all.iter().find(|(_, l)| same(l)).map(|(old, _)| *old);
        let Some(live) = old.and_then(|old| all.remove(&old)) else {
            return false;
        };
        let mut state = lock(&live.state);
        state.ticket = ticket;
        state.on_card = None;
        if state.announced {
            let silence = None;
            self.mail.event(Event::CaptureOpened { ticket, silence });
        }
        drop(state);
        lock(&self.waiting).remove(&ticket);
        all.insert(ticket, live);
        true
    }

    fn open_screen(self: &Arc<Self>, ticket: Ticket, id: u64, sound: bool, slot: VideoSlot) {
        let Some(target) = lock(&self.table).targets.get(&id).copied() else {
            let why = "essa escolha é de uma lista antiga: abra a lista de novo";
            return self.failed(ticket, CaptureError::Other(why.into()));
        };
        let sounding = match sound {
            true => Sounding::Opening,
            false => {
                tracing::info!("a tela vai sem som: a opção não foi marcada, pedido {ticket}");
                Sounding::Off(Silence::NotAsked)
            }
        };
        let source = self.eyes.screen(target);
        let started = self.start(ticket, Video::Screen, None, sounding, source, slot);
        let Some(live) = started.filter(|_| sound) else {
            return;
        };
        let (inner, theirs) = (self.clone(), live.clone());
        let opening = aside("som-da-tela", move || {
            inner.open_sound(ticket, target, &theirs);
        });
        if let Err(err) = opening {
            tracing::error!("não consegui abrir o som da tela: {err}");
            lock(&live.state).sound = Sounding::Off(Silence::Broken);
            self.announce(&live);
        }
    }

    fn open_sound(self: &Arc<Self>, ticket: Ticket, target: Target, live: &Arc<Live>) {
        let what = match target {
            Target::Monitor(_) => Shared::Screen,
            Target::Window(window) => Shared::Window(window.number()),
        };
        tracing::info!(
            "som da tela, pedido {ticket}: {}",
            match what {
                Shared::Screen => "do PC todo, menos o app",
                Shared::Window(_) => "só do programa da janela",
            }
        );
        let (inner, theirs) = (Arc::downgrade(self), Arc::downgrade(live));
        let opened = self.sound.share(ticket as u32, what, move |packet| {
            let (Some(inner), Some(live)) = (inner.upgrade(), theirs.upgrade()) else {
                return;
            };
            if inner.is_feeding(&live) {
                let (time, last) = (packet.time, packet.last);
                let of = SoundOf::Screen;
                inner.net.sound(of, time, 0.0, last, packet.data);
            }
        });
        let mut state = lock(&live.state);
        // Demorou demais, desistiram ou o vigia já cortou: aqui ele só é solto.
        if live.closed.load(Relaxed) || !matches!(state.sound, Sounding::Opening) {
            return;
        }
        state.sound = match opened {
            Ok(sound) => Sounding::On(sound),
            Err(err) => {
                tracing::warn!("a tela vai sem som: {err}");
                Sounding::Off(match err {
                    ScreenError::OwnWindow => Silence::OwnWindow,
                    ScreenError::WindowClosed => Silence::Stopped,
                    ScreenError::NotSeparated(_) => Silence::NotSplit,
                    ScreenError::UnknownOwner | ScreenError::Codec(_) => Silence::Broken,
                })
            }
        };
        drop(state);
        self.announce(live);
    }

    fn start(
        self: &Arc<Self>,
        ticket: Ticket,
        kind: Video,
        camera: Option<String>,
        sound: Sounding,
        source: Box<dyn Source>,
        slot: VideoSlot,
    ) -> Option<Arc<Live>> {
        let live = Arc::new(Live {
            number: Card::number(),
            kind,
            camera,
            slot,
            closed: AtomicBool::new(false),
            broadcast: Mutex::default(),
            state: Mutex::new(State {
                ticket,
                opened: None,
                announced: false,
                sound,
                lanes: Default::default(),
                on_card: None,
                settled: false,
            }),
        });
        let mut all = lock(&self.live);
        if !lock(&self.waiting).remove(&ticket) {
            // Desistiram enquanto o Windows respondia.
            return None;
        }
        // Daqui em diante dá pra fechar ela. Quem fechar já espera a transmissão estar no lugar.
        let mut place = lock(&live.broadcast);
        all.insert(ticket, live.clone());
        drop(all);
        let lens = Lens {
            source,
            pass: None,
            inner: self.clone(),
            live: live.clone(),
            fps: 0,
            since: Instant::now(),
            waited: Duration::ZERO,
            came: 0,
        };
        let (inner, theirs) = (self.clone(), live.clone());
        let started = Broadcast::start(
            self.graphics.clone(),
            Box::new(lens),
            None,
            None,
            self.engine,
            self.shown.load(Relaxed).then_some(MINE),
            move |sent| inner.heard(&theirs, sent),
        );
        match started {
            Ok(broadcast) => {
                *place = Some(broadcast);
                drop(place);
                Some(live)
            }
            Err(err) => {
                drop(place);
                lock(&self.live).remove(&ticket);
                self.failed(ticket, error(err));
                None
            }
        }
    }

    /// Responde ao pedido quando a imagem abriu e já se sabe se o som vai junto.
    fn announce(&self, live: &Live) {
        let mut state = lock(&live.state);
        if state.announced || state.opened.is_none() || live.closed.load(Relaxed) {
            return;
        }
        let silence = match (&state.sound, live.kind) {
            (Sounding::Opening, _) => return,
            (Sounding::Off(why), Video::Screen) => Some(*why),
            (Sounding::Off(_), Video::Cam) | (Sounding::On(_), _) => None,
        };
        state.announced = true;
        let ticket = state.ticket;
        // A de antes para de mandar aqui, mesmo que ainda não tenha sido fechada.
        self.feed(live.kind).store(live.number, Relaxed);
        self.net.video_track(live.kind, true);
        if live.kind == Video::Screen {
            self.net.screen_sound_track(silence.is_none());
        }
        self.mail.event(Event::CaptureOpened { ticket, silence });
        tracing::info!("{:?} aberta, pedido {ticket}", live.kind);
    }

    fn close(&self, ticket: Ticket) {
        let live = {
            let mut all = lock(&self.live);
            lock(&self.waiting).remove(&ticket);
            all.remove(&ticket)
        };
        if let Some(live) = live {
            tracing::info!("{:?} fechando, pedido {ticket}", live.kind);
            self.release(&live);
        }
    }

    fn close_all(&self) {
        let all = {
            let mut all = lock(&self.live);
            lock(&self.waiting).clear();
            std::mem::take(&mut *all)
        };
        all.values().for_each(|live| self.release(live));
    }

    fn release(&self, live: &Live) {
        // Com o estado na mão, um `announce` ou já passou ou nem começa.
        let sound = {
            let mut state = lock(&live.state);
            live.closed.store(true, Relaxed);
            std::mem::replace(&mut state.sound, Sounding::Off(Silence::Stopped))
        };
        let feed = self.feed(live.kind);
        let mine = feed.compare_exchange(live.number, NOBODY, Relaxed, Relaxed);
        if mine.is_ok() {
            self.net.video_track(live.kind, false);
            if live.kind == Video::Screen {
                self.net.screen_sound_track(false);
            }
            live.slot.clear();
        }
        self.card.fine(live.number);
        let broadcast = lock(&live.broadcast).take();
        drop_aside((sound, broadcast));
    }

    fn encode(&self, ticket: Ticket, wanted: [Option<Encoding>; 2]) {
        tracing::debug!("pedido {ticket}: {wanted:?}");
        let Some(live) = self.find(ticket) else {
            return;
        };
        let settings = wanted.map(|wanted| {
            wanted.map(|e| LaneSettings {
                max: Size::new(e.width, e.height),
                fps: e.fps,
                bitrate: e.bitrate,
            })
        });
        let mut state = lock(&live.state);
        for (now, wanted) in state.lanes.iter_mut().zip(&settings) {
            if now.on != wanted.is_some() {
                *now = LaneNow {
                    on: wanted.is_some(),
                    ..LaneNow::default()
                };
            }
            now.shots = 0;
        }
        state.settled = false;
        self.tell_encoder(&mut state);
        drop(state);
        if let Some(broadcast) = &*lock(&live.broadcast) {
            for (lane, settings) in LANES.into_iter().zip(settings) {
                broadcast.set_lane(lane, settings);
            }
        };
    }

    /// Basta uma no processador pra ser `false`.
    fn tell_encoder(&self, state: &mut State) {
        let known = state.lanes.iter().filter(|now| now.on);
        let known: Vec<_> = known.filter_map(|now| now.on_card).collect();
        let on_card = !known.contains(&false);
        if !known.is_empty() && state.on_card.replace(on_card) != Some(on_card) {
            let ticket = state.ticket;
            self.mail.event(Event::Encoder { ticket, on_card });
        }
    }

    fn silence(&self, ticket: Ticket, why: Silence) {
        let Some(live) = self.find(ticket) else {
            return;
        };
        let new = Sounding::Off(why);
        let old = std::mem::replace(&mut lock(&live.state).sound, new);
        if self.is_feeding(&live) {
            self.net.screen_sound_track(false);
        }
        // Pode ser a própria thread do som avisando.
        drop_aside(old);
        self.announce(&live);
    }

    /// Na thread da compressão.
    fn heard(&self, live: &Arc<Live>, sent: jambo_video::Sent) {
        use jambo_video::Sent as Heard;
        if live.closed.load(Relaxed) {
            return;
        }
        match sent {
            Heard::Opened => {
                lock(&live.state).opened = Some(Instant::now());
                self.announce(live);
            }
            Heard::Packet(lane, packet) => self.packet(live, lane, packet),
            Heard::Preview(frame) => {
                if self.is_feeding(live) && !show(&live.slot, &frame) {
                    tracing::warn!("um quadro seu não serviu pra mostrar");
                }
            }
            Heard::Paused(why) => {
                let ticket = lock(&live.state).ticket;
                let why = match why {
                    jambo_video::Pause::Minimized => Pause::Minimized,
                    jambo_video::Pause::ExclusiveGame => Pause::ExclusiveGame,
                    jambo_video::Pause::Blocked => Pause::Blocked,
                };
                self.mail.event(Event::CapturePaused { ticket, why });
            }
            Heard::Resumed => {
                let ticket = lock(&live.state).ticket;
                self.mail.event(Event::CaptureResumed(ticket));
            }
            Heard::Engine {
                lane,
                on_card,
                name,
            } => {
                tracing::info!("{lane:?} comprimida por {name}");
                let mut state = lock(&live.state);
                state.lanes[lane as usize].on_card = Some(on_card);
                self.tell_encoder(&mut state);
            }
            Heard::GpuLost => self.card.lost(live.number),
            Heard::GpuBack => self.card.fine(live.number),
            Heard::Ended(err) => {
                // Com a lista na mão: uma troca de número não passa no meio.
                let mut all = lock(&self.live);
                let (ticket, opened) = {
                    let state = lock(&live.state);
                    (state.ticket, state.announced)
                };
                all.remove(&ticket);
                drop(all);
                self.release(live);
                let error = error(err);
                self.mail.event(match opened {
                    true => Event::CaptureLost { ticket, error },
                    false => Event::CaptureFailed { ticket, error },
                });
            }
        }
    }

    fn packet(&self, live: &Live, lane: Lane, packet: Packet) {
        {
            let mut state = lock(&live.state);
            let now = &mut state.lanes[lane as usize];
            now.bytes += packet.data.len() as u64;
            now.frames += 1;
            now.shots += 1;
            if packet.keyframe {
                let size = h264::inspect(&packet.data).ok().and_then(|seen| seen.size);
                if let Some(size) = size {
                    now.size = (size.width, size.height);
                }
            }
        }
        if self.is_feeding(live) {
            let (time, key) = (packet.time_us, packet.keyframe);
            self.net.picture(live.kind, lane, time, key, packet.data);
        }
    }

    /// Uma vez por segundo, na thread da compressão, com a fonte andando.
    fn second(&self, live: &Live, came: f32) {
        let mut state = lock(&live.state);
        let late = state.opened.is_some_and(|at| at.elapsed() > SOUND_PATIENCE);
        if late && matches!(state.sound, Sounding::Opening) {
            tracing::warn!("o som da tela não respondeu");
            state.sound = Sounding::Off(Silence::Broken);
            drop(state);
            return self.announce(live);
        }
        let shots = state.lanes.iter_mut().filter(|now| now.on);
        let shots = shots.map(|now| std::mem::take(&mut now.shots)).max();
        let Some(shots) = shots.filter(|_| state.announced) else {
            return;
        };
        if state.settled {
            let (ticket, sent) = (state.ticket, shots as f32);
            self.mail.event(Event::Frames { ticket, came, sent });
        }
        state.settled |= shots > 0;
    }
}

/// A fonte de verdade, com o que o programa precisa em volta: a vez da câmera e a contagem.
struct Lens {
    source: Box<dyn Source>,
    /// Depois da fonte: a câmera já está solta quando a vez passa.
    pass: Option<Pass>,
    inner: Arc<Inner>,
    live: Arc<Live>,
    fps: u32,
    since: Instant,
    waited: Duration,
    came: u32,
}

impl Lens {
    /// Espera a captura de antes soltar esta mesma câmera.
    fn wait_turn(&mut self, id: &str) -> Result<(), VideoError> {
        let cameras = self.inner.cameras.clone();
        let until = Instant::now() + CAMERA_PATIENCE;
        let mut busy = lock(&cameras.busy);
        // Quem já desistiu nem acende a câmera.
        while self.live.closed.load(Relaxed) || !busy.insert(id.to_owned()) {
            if self.live.closed.load(Relaxed) || Instant::now() >= until {
                return Err(VideoError::Stuck("esperar a câmera ficar livre"));
            }
            let wait = cameras.freed.wait_timeout(busy, Duration::from_millis(50));
            busy = wait.unwrap_or_else(PoisonError::into_inner).0;
        }
        drop(busy);
        let id = id.to_owned();
        self.pass = Some(Pass { cameras, id });
        tracing::info!("abrindo a câmera");
        Ok(())
    }

    fn start_over(&mut self) {
        (self.since, self.waited, self.came) = (Instant::now(), Duration::ZERO, 0);
    }
}

impl Source for Lens {
    fn open(&mut self, gpu: &Gpu) -> Result<(), VideoError> {
        if let Some(id) = self.live.camera.clone().filter(|_| self.pass.is_none()) {
            self.wait_turn(&id)?;
        }
        self.source.open(gpu)
    }

    fn tune(&mut self, max: Size, fps: u32) {
        self.fps = fps;
        self.source.tune(max, fps);
    }

    fn next(&mut self, patience: Duration) -> Result<Next, VideoError> {
        let asked = Instant::now();
        let next = self.source.next(patience)?;
        self.waited += asked.elapsed();
        match next {
            Next::Frame(_) => self.came += 1,
            Next::Same => {}
            Next::Paused(_) => self.start_over(),
        }
        let over = self.since.elapsed();
        if over >= Duration::from_secs(1) {
            let mut came = self.came as f32 / over.as_secs_f32();
            if self.waited.as_secs_f32() < over.as_secs_f32() * BUSY {
                came = came.max(self.fps as f32);
            }
            self.inner.second(&self.live, came);
            self.start_over();
        }
        Ok(next)
    }
}

fn error(error: VideoError) -> CaptureError {
    match error {
        VideoError::WindowClosed => CaptureError::WindowClosed,
        VideoError::MonitorGone => CaptureError::MonitorGone,
        VideoError::Minimized => CaptureError::Minimized,
        VideoError::CameraGone => CaptureError::CameraGone,
        VideoError::CameraBusy => CaptureError::CameraBusy,
        VideoError::CameraBlocked => CaptureError::CameraBlocked,
        VideoError::CameraFormat => CaptureError::CameraFormat,
        VideoError::NoCodec(_) => CaptureError::NoCodec,
        VideoError::Stuck(_) => CaptureError::NoAnswer,
        VideoError::GpuLost
        | VideoError::OtherGpu
        | VideoError::Unsupported(_)
        | VideoError::Rejected(_)
        | VideoError::Windows { .. } => CaptureError::Other(error.to_string()),
    }
}
