//! Com quem falar: segue a presença, liga, atende, escolhe uma conexão só e insiste.
//!
//! Cada pessoa do canal tem uma tarefa (`attend`) que cuida da conexão com ela. Quem tem o id
//! menor liga primeiro e é quem decide qual conexão vale, dizendo `Welcome` nela. O outro só
//! obedece: assim os dois lados nunca escolhem conexões diferentes.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    net::IpAddr,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

use iroh::{
    endpoint::{
        ConnectError, ConnectingError, Connection, ConnectionError, RecvStream, SendStream,
        TransportErrorCode, VarInt,
    },
    protocol::{AcceptError, ProtocolHandler},
    Endpoint, PublicKey,
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch, Notify},
    task::{AbortHandle, JoinHandle, JoinSet},
};

use super::{
    control::{self, Broken, Control, Hello, ABILITY_MEDIA, ABILITY_RUN, ABILITY_SIDE},
    link::{self, Epochs, Link, CONTROL_PRIORITY, VIDEO},
    queue::Inbox,
    side::{self, Opener},
    video::KEY_EVERY,
    Down, Hit, Layer, LinkFailure, LinkState, LinkView, Media, MediaError, MediaEvent, OutFrame,
    OutSound, Sending, SoundPacket, SoundTrack, Track, VideoFrame, VideoTrack, ALPN,
    MAX_FRAME_BYTES, MAX_SOUND_BYTES, MAX_VIEWING, MAX_WAITING, VERSION,
};
use crate::{door::Leftovers, presence::short_id, views::MemberView};

/// Os motivos de fechar uma conexão ou um stream, como vão pela rede.
pub(super) mod code {
    pub(crate) const LEFT: u32 = 1;
    pub(crate) const NOT_SEEN: u32 = 2;
    pub(crate) const GARBAGE: u32 = 3;
    pub(crate) const DUPLICATE: u32 = 4;
    pub(crate) const REPLACED: u32 = 5;
    pub(crate) const OFF: u32 = 6;
    pub(crate) const SILENT: u32 = 7;
    pub(crate) const BUSY: u32 = 8;
    pub(crate) const ABANDONED: u32 = 9;
    pub(crate) const TWIN: u32 = 10;
    pub(crate) const AGAIN: u32 = 11;
}

/// Os tempos, juntos pra os testes poderem encurtar.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Timing {
    /// Quanto o id maior espera o outro ligar antes de tentar também.
    pub(super) other_first: Duration,
    /// Uma tentativa de ligar.
    pub(super) dial: Duration,
    /// Quanto uma conexão espera a presença confirmar a pessoa.
    pub(super) presence: Duration,
    /// Sem notícia por isso, a conexão aparece como "reconectando".
    pub(super) quiet: Duration,
    /// Sem notícia por isso e com outro caminho aberto, tenta outra conexão sem largar esta.
    pub(super) stall: Duration,
    /// Sem notícia por isso, começa outra.
    pub(super) dead: Duration,
    /// Quanto a mídia fora do ar ainda segura quem sumiu da presença.
    pub(super) hold: Duration,
    pub(super) retry_min: Duration,
    pub(super) retry_max: Duration,
    /// De quanto em quanto tempo tentar quem recusou por ser antigo.
    pub(super) outdated: Duration,
    /// Quanto deixar de lado quem mandou lixo.
    pub(super) banned: Duration,
    /// Quanto uma conversa fica no intermediário antes da primeira procura do caminho direto. Cada
    /// nova espera dobra.
    pub(super) detour: Duration,
    /// Do começo de uma procura ao da próxima, com quem for: cada uma gasta um pouco do canal, e
    /// ele pode estar cheio só de voz.
    pub(super) between: Duration,
    /// Quanto dura cada procura: o iroh insiste por uns 6 s.
    pub(super) seeking: Duration,
    /// Quanto ficar sem bater no roteador da outra pessoa antes de combinar quem bate primeiro. Os
    /// que estranham quem chega sem ser chamado esquecem em até 35 s, e o iroh insiste por uns 4,5 s
    /// cada vez que bate.
    pub(super) calm: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            other_first: Duration::from_secs(3),
            dial: Duration::from_secs(10),
            presence: Duration::from_secs(15),
            quiet: Duration::from_millis(2_500),
            stall: Duration::from_millis(1_200),
            dead: Duration::from_secs(8),
            hold: Duration::from_secs(5),
            retry_min: Duration::from_millis(500),
            retry_max: Duration::from_secs(15),
            outdated: Duration::from_secs(30),
            banned: Duration::from_secs(60),
            detour: Duration::from_secs(5),
            between: Duration::from_secs(8),
            seeking: Duration::from_secs(7),
            calm: Duration::from_secs(42),
        }
    }
}

/// Uma pessoa online há esse tempo sem dizer a versão é de uma versão antiga.
const VERSION_WAIT: Duration = Duration::from_secs(12);

/// Tentativas seguidas até contar pra pessoa que falhou.
const FAILED_AFTER: u32 = 3;

/// Pacotes de som de cada pessoa e trilha esperando o app: meio segundo.
const SOUND_INBOX: usize = 25;

/// Quadros de cada vídeo esperando o app.
const VIDEO_INBOX: usize = 60;

const TICK: Duration = Duration::from_millis(100);

/// De quanto em quanto tempo ligar por outro caminho enquanto o de agora está mudo.
const REDIAL_EVERY: Duration = Duration::from_secs(3);

/// Conexão direta sem reserva por isso é refeita. Se a outra pessoa não tem intermediário, não
/// adianta: para na segunda.
const REFRESH: Duration = Duration::from_secs(3);
const MAX_REFRESH: u32 = 2;

/// Conversa no intermediário procura o caminho direto: quem liga tenta logo estas vezes, e depois os
/// dois lados se revezam, combinando quem bate primeiro. O iroh procura sozinho quando nasce uma
/// conexão ou muda um endereço; fora isso, só uma vez por minuto.
const QUICK_DETOURS: u32 = 2;
/// A espera entre as procuras combinadas dobra até isto.
const MAX_REST: Duration = Duration::from_secs(600);
/// Do pedido pra outra pessoa bater até a procura: o pedido vai pelo intermediário.
const KNOCK_AHEAD: Duration = Duration::from_millis(1_500);
/// De quanto em quanto tempo olhar se a rede deste PC mudou.
const LOOK: Duration = Duration::from_secs(2);

/// Tarefa que para quando ninguém mais cuida dela.
#[derive(Debug)]
struct Task<T>(JoinHandle<T>);

impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Debug)]
struct Person {
    who: Arc<str>,
    link: Option<Arc<Link>>,
    /// O estado sem conexão. Com ela, quem diz é o [`Link`].
    state: LinkState,
    since: Instant,
    attempts: u32,
    /// Última vez que a mídia esteve de pé.
    last_up: Option<Instant>,
    /// Sumiu da presença sem dizer que saiu.
    gone: bool,
    want: [bool; 2],
    epochs: Epochs,
    /// Conexões que ela abriu, já confirmadas pela presença.
    incoming: mpsc::Sender<Call>,
    retry: Arc<Notify>,
    shown: Option<LinkState>,
    _task: Task<()>,
}

/// Uma conexão com alguém, pronta pra se apresentar.
#[derive(Debug)]
pub(super) struct Call {
    conn: Connection,
    /// Fui eu que liguei.
    mine: bool,
    /// Veio por uma porta nova (ADR 0029).
    side: bool,
}

impl Call {
    pub(super) fn side(conn: Connection, mine: bool) -> Self {
        Self {
            conn,
            mine,
            side: true,
        }
    }
}

/// O que o app decidiu mandar pra alguém. Vale também depois de a pessoa sair e voltar.
#[derive(Debug, Clone, Copy)]
struct Serve {
    video: [Option<Layer>; 2],
    screen_sound: bool,
}

impl Default for Serve {
    fn default() -> Self {
        Self {
            video: [Some(Layer::Good); 2],
            screen_sound: true,
        }
    }
}

/// O que se sabe da versão de alguém do grupo.
#[derive(Debug)]
struct Seen {
    since: Instant,
    version: Option<u32>,
    refused: bool,
}

#[derive(Debug, Default)]
struct State {
    enabled: bool,
    closed: bool,
    people: HashMap<PublicKey, Person>,
    seen: HashMap<PublicKey, Seen>,
    serve: HashMap<PublicKey, Serve>,
    /// As trilhas ligadas: voz e som da tela, câmera e tela.
    sound: [bool; 2],
    video: [bool; 2],
    /// A última época usada. Cada trilha ligada e cada conexão ganham uma nova.
    epoch: u16,
    asked_key: [[Option<Instant>; 2]; 2],
    activity: (bool, Vec<[u8; 32]>),
    roster: Roster,
}

/// O que a presença disse por último.
#[derive(Debug, Clone, Default)]
struct Roster {
    /// O meu canal.
    channel: Option<String>,
    others: HashMap<PublicKey, Other>,
}

#[derive(Debug, Clone)]
struct Other {
    id: String,
    online: bool,
    channel: Option<String>,
}

impl Roster {
    fn new(members: Vec<MemberView>) -> Self {
        let mut roster = Self::default();
        for member in members {
            if member.is_me {
                roster.channel = member.channel;
            } else if let Ok(key) = PublicKey::from_z32(&member.id) {
                let other = Other {
                    id: member.id,
                    online: member.online,
                    channel: member.channel,
                };
                roster.others.insert(key, other);
            }
        }
        roster
    }

    /// Está no mesmo canal que eu.
    fn is_here(&self, other: &Other) -> bool {
        other.online && self.channel.is_some() && other.channel == self.channel
    }
}

impl State {
    fn next_epoch(&mut self) -> u16 {
        self.epoch = self.epoch.wrapping_add(1);
        self.epoch
    }

    fn serve(&self, key: &PublicKey) -> Serve {
        self.serve.get(key).copied().unwrap_or_default()
    }

    fn links(&self) -> impl Iterator<Item = &Arc<Link>> {
        self.people.values().filter_map(|p| p.link.as_ref())
    }

    /// A chave de alguém que está no meu canal.
    fn key_of(&self, who: &str) -> Result<PublicKey, MediaError> {
        let key = PublicKey::from_z32(who).map_err(|_| MediaError::NotHere)?;
        let here = self.people.contains_key(&key);
        here.then_some(key).ok_or(MediaError::NotHere)
    }

    fn find(&mut self, who: &str) -> Result<&mut Person, MediaError> {
        let key = self.key_of(who)?;
        self.people.get_mut(&key).ok_or(MediaError::NotHere)
    }
}

#[derive(Debug)]
pub(crate) struct Shared {
    pub(super) endpoint: Endpoint,
    /// Quem bate direto neste PC passa por aqui.
    pub(super) door: Leftovers,
    me: String,
    /// Diferente a cada vez que o app abre.
    run: u32,
    clock: Instant,
    pub(super) timing: Timing,
    rt: Handle,
    state: Mutex<State>,
    /// Uma lista de presença por vez: uma velha não pode passar por cima da nova.
    turn: Mutex<()>,
    /// Sobe quando alguém entra na lista de pessoas do canal.
    changed: watch::Sender<u64>,
    waiting: Mutex<HashMap<PublicKey, u64>>,
    /// A vez de procurar o caminho direto: uma pessoa de cada vez, por ordem de chegada. Guarda
    /// quando começou a última procura.
    seeking: tokio::sync::Mutex<Option<Instant>>,
    /// Como abrir uma porta nova. Sem isso, este PC não promete saber.
    pub(super) opener: Option<Opener>,
    /// As portas novas abertas agora.
    pub(super) sides: Mutex<HashMap<PublicKey, Endpoint>>,
    #[cfg(test)]
    pub(super) searches: Mutex<Vec<Searched>>,
    pub(super) sound: Inbox<SoundPacket>,
    pub(super) video: Inbox<VideoFrame>,
    events: Mutex<Option<mpsc::UnboundedSender<MediaEvent>>>,
    /// Num teste, com quem a ligação está cortada.
    #[cfg(any(test, feature = "lab"))]
    cut: Mutex<HashSet<[u8; 32]>>,
}

impl Media {
    pub(crate) fn new(endpoint: Endpoint, timing: Timing, opener: Option<Opener>) -> Self {
        // Só precisa ser diferente da vez anterior.
        let start = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let shared = Arc::new(Shared {
            me: endpoint.id().to_z32(),
            endpoint,
            door: Leftovers::default(),
            run: start as u32,
            clock: Instant::now(),
            timing,
            rt: Handle::current(),
            state: Mutex::new(State {
                epoch: (start / 1_000) as u16,
                ..State::default()
            }),
            turn: Mutex::new(()),
            changed: watch::Sender::new(0),
            waiting: Mutex::default(),
            seeking: tokio::sync::Mutex::default(),
            opener,
            sides: Mutex::default(),
            #[cfg(test)]
            searches: Mutex::default(),
            sound: Inbox::new(SOUND_INBOX),
            video: Inbox::new(VIDEO_INBOX),
            events: Mutex::new(None),
            #[cfg(any(test, feature = "lab"))]
            cut: Mutex::default(),
        });
        tokio::spawn(housekeeping(Arc::downgrade(&shared)));
        Self { shared }
    }

    /// A porta de entrada, pro roteador do iroh consultar.
    pub(crate) fn door(&self) -> Leftovers {
        self.shared.door.clone()
    }

    pub(crate) fn protocol(&self) -> Protocol {
        Protocol(self.shared.clone())
    }

    /// A presença ou o meu canal mudou. `members` é chamado na vez certa, pra não usar uma
    /// lista que já ficou velha.
    pub(crate) fn follow(&self, members: impl FnOnce() -> Vec<MemberView>) {
        let _turn = self.shared.turn.lock().unwrap();
        let roster = Roster::new(members());
        self.shared.state.lock().unwrap().roster = roster;
        self.shared.follow();
    }

    /// Um amigo contou a versão da mídia dele.
    pub(crate) fn heard_version(&self, who: &str, version: Option<u32>) {
        self.shared.heard_version(who, version);
    }

    /// Fecha tudo de vez.
    pub(crate) fn close(&self) {
        self.shared.close();
    }
}

#[cfg(any(test, feature = "lab"))]
impl Shared {
    pub(crate) fn set_cut(&self, who: [u8; 32], cut: bool) {
        let mut cuts = self.cut.lock().unwrap();
        if cut {
            cuts.insert(who);
        } else {
            cuts.remove(&who);
        }
    }

    pub(crate) fn is_cut(&self, who: &[u8; 32]) -> bool {
        self.cut.lock().unwrap().contains(who)
    }
}

#[cfg(not(any(test, feature = "lab")))]
impl Shared {
    /// Só um teste corta a ligação de propósito: veja `lab`.
    pub(crate) fn is_cut(&self, _who: &[u8; 32]) -> bool {
        false
    }
}

impl Shared {
    /// Espera a ligação com alguém não estar cortada: o que vem por stream atrasa, não some.
    pub(super) async fn until_linked(&self, who: &[u8; 32]) {
        while self.is_cut(who) {
            tokio::time::sleep(TICK).await;
        }
    }

    /// Microssegundos desde que o nó abriu, pras medidas daqui.
    pub(super) fn now_us(&self) -> u64 {
        self.clock.elapsed().as_micros() as u64
    }

    fn emit(&self, event: MediaEvent) {
        if let Some(events) = &*self.events.lock().unwrap() {
            let _ = events.send(event);
        }
    }

    pub(super) fn enable(self: &Arc<Self>) -> mpsc::UnboundedReceiver<MediaEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        *self.events.lock().unwrap() = Some(tx);
        let _turn = self.turn.lock().unwrap();
        self.state.lock().unwrap().enabled = true;
        self.follow();
        rx
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.state.lock().unwrap().enabled
    }

    /// Acerta as conexões com o que a presença diz.
    fn follow(self: &Arc<Self>) {
        let mut left = Vec::new();
        let mut arrived = false;
        {
            let mut state = self.state.lock().unwrap();
            let state = &mut *state;
            if !state.enabled || state.closed {
                return;
            }
            let roster = &state.roster;
            let online = |key: &PublicKey| roster.others.get(key).is_some_and(|o| o.online);
            state.seen.retain(|key, _| online(key));
            for key in roster.others.keys().filter(|key| online(key)) {
                state.seen.entry(*key).or_insert_with(|| Seen {
                    since: Instant::now(),
                    version: None,
                    refused: false,
                });
            }

            let keys: Vec<PublicKey> = state.people.keys().copied().collect();
            for key in keys {
                let other = roster.others.get(&key);
                // Sumir da presença não é sair: o gossip engasga com a voz perfeita. Sair é
                // estar online em outro lugar, ou eu ter saído.
                let vanished = roster.channel.is_some() && other.is_some_and(|o| !o.online);
                if let Some(person) = state.people.get_mut(&key) {
                    person.gone = vanished;
                }
                if !vanished && !other.is_some_and(|o| roster.is_here(o)) {
                    left.extend(state.people.remove(&key));
                }
            }
            for (key, other) in roster.others.iter().filter(|(_, o)| roster.is_here(o)) {
                if !state.people.contains_key(key) {
                    state.people.insert(*key, self.meet(*key, &other.id));
                    arrived = true;
                }
            }
        }
        for person in left {
            self.leave(person);
        }
        if arrived {
            self.changed.send_modify(|n| *n = n.wrapping_add(1));
        }
    }

    /// Uma pessoa entrou no meu canal (ou eu no dela).
    fn meet(self: &Arc<Self>, key: PublicKey, id: &str) -> Person {
        let (incoming, calls) = mpsc::channel(2);
        let retry = Arc::new(Notify::new());
        let who: Arc<str> = id.into();
        let task = attend(self.clone(), key, who.clone(), calls, retry.clone());
        Person {
            who,
            link: None,
            state: LinkState::Connecting,
            since: Instant::now(),
            attempts: 0,
            last_up: None,
            gone: false,
            want: [false; 2],
            epochs: Epochs::default(),
            incoming,
            retry,
            shown: None,
            _task: Task(self.rt.spawn(task)),
        }
    }

    /// Corta alguém na hora.
    fn leave(&self, person: Person) {
        if let Some(link) = &person.link {
            link.close(code::LEFT, Down::Left);
            self.discard(link);
            self.emit(MediaEvent::Down {
                who: person.who.clone(),
                why: Down::Left,
            });
        }
    }

    /// Nada mais dessa conexão chega ao app, nem o que já esperava na fila.
    fn discard(&self, link: &Link) {
        link.retire();
        for track in 0..2 {
            self.sound.forget((link.key(), track));
            self.video.forget((link.key(), track));
        }
    }

    fn close(&self) {
        let people = {
            let mut state = self.state.lock().unwrap();
            state.closed = true;
            std::mem::take(&mut state.people)
        };
        for person in people.into_values() {
            self.leave(person);
        }
        self.changed.send_modify(|n| *n = n.wrapping_add(1));
        self.sound.close();
        self.video.close();
    }

    fn heard_version(&self, who: &str, version: Option<u32>) {
        let Ok(key) = PublicKey::from_z32(who) else {
            return;
        };
        let mut state = self.state.lock().unwrap();
        let Some(seen) = state.seen.get_mut(&key) else {
            return;
        };
        let before = std::mem::replace(&mut seen.version, version);
        // Trocou de versão, ou voltou a aceitar: não precisa esperar a próxima tentativa. Com o
        // mesmo número que já não servia, tentar só faria o aviso piscar a cada anúncio.
        let hope = version.is_some() && (version != before || version == Some(VERSION));
        if hope && std::mem::take(&mut seen.refused) {
            if let Some(person) = state.people.get(&key) {
                person.retry.notify_one();
            }
        }
    }

    pub(super) fn needs_update(&self, who: &str) -> Option<bool> {
        let key = PublicKey::from_z32(who).ok()?;
        let state = self.state.lock().unwrap();
        let connected = state.people.get(&key).is_some_and(|p| p.link.is_some());
        let seen = state.seen.get(&key)?;
        if connected {
            return Some(false);
        }
        let Some(version) = seen.version else {
            return (seen.refused || seen.since.elapsed() > VERSION_WAIT).then_some(true);
        };
        Some(version < VERSION || (seen.refused && version == VERSION))
    }

    // O que o app manda.

    pub(super) fn set_track(&self, track: Track, on: bool) {
        let mut state = self.state.lock().unwrap();
        match track {
            Track::Sound(sound) => state.sound[sound as usize] = on,
            Track::Video(video) => state.video[video as usize] = on,
        }
        let epoch = state.next_epoch();
        for person in state.people.values_mut() {
            let mine = match track {
                Track::Sound(sound) => &mut person.epochs.sound[sound as usize],
                Track::Video(video) => &mut person.epochs.video[video as usize],
            };
            *mine = on.then_some(epoch);
            if let Some(link) = &person.link {
                link.set_epochs(person.epochs);
            }
        }
        drop(state);
        self.ask_keys();
    }

    pub(super) fn send_sound(&self, track: SoundTrack, packet: OutSound) -> Result<(), MediaError> {
        if packet.data.is_empty() {
            return Err(MediaError::OutOfLimits);
        }
        if packet.data.len() > MAX_SOUND_BYTES {
            return Err(MediaError::TooBig {
                max: MAX_SOUND_BYTES,
            });
        }
        let now = Instant::now();
        let state = self.state.lock().unwrap();
        if !state.sound[track as usize] {
            return Err(MediaError::TrackOff);
        }
        for (key, person) in &state.people {
            let Some(link) = &person.link else { continue };
            // O som da tela só vai junto com ela, e se o app deixar.
            if track == SoundTrack::Voice || (state.serve(key).screen_sound && link.shows_screen())
            {
                link.push_sound(track, &packet, now);
            }
        }
        Ok(())
    }

    pub(super) fn send_video(
        &self,
        track: VideoTrack,
        layer: Layer,
        frame: OutFrame,
    ) -> Result<usize, MediaError> {
        let state = self.state.lock().unwrap();
        if !state.video[track as usize] {
            return Err(MediaError::TrackOff);
        }
        if frame.data.is_empty() || frame.data.len() > MAX_FRAME_BYTES {
            // Sem este, os próximos não servem: recomeça num quadro-chave.
            for link in state.links() {
                link.cut(track);
            }
            drop(state);
            self.ask_keys();
            return Err(MediaError::TooBig {
                max: MAX_FRAME_BYTES,
            });
        }
        let now = Instant::now();
        let sent = state
            .links()
            .filter(|link| link.push_video(track, layer, &frame, now));
        Ok(sent.count())
    }

    pub(super) fn serve(
        &self,
        who: &str,
        track: VideoTrack,
        layer: Option<Layer>,
    ) -> Result<(), MediaError> {
        {
            let mut state = self.state.lock().unwrap();
            let key = state.key_of(who)?;
            state.serve.entry(key).or_default().video[track as usize] = layer;
            if let Some(link) = state.people.get(&key).and_then(|p| p.link.as_ref()) {
                link.set_lane(track, |lane| lane.2 = layer);
            }
        }
        self.ask_keys();
        Ok(())
    }

    pub(super) fn serve_sound(&self, who: &str, on: bool) -> Result<(), MediaError> {
        let mut state = self.state.lock().unwrap();
        let key = state.key_of(who)?;
        state.serve.entry(key).or_default().screen_sound = on;
        Ok(())
    }

    pub(super) fn report_bad(&self, who: &str) -> Result<(), MediaError> {
        let mut state = self.state.lock().unwrap();
        if let Some(link) = &state.find(who)?.link {
            link.report_bad();
        }
        Ok(())
    }

    pub(super) fn watch(&self, who: &str, track: VideoTrack, on: bool) -> Result<(), MediaError> {
        let mut state = self.state.lock().unwrap();
        let person = state.find(who)?;
        if person.want[track as usize] != on {
            person.want[track as usize] = on;
            if let Some(link) = &person.link {
                link.say_want(person.want);
            }
        }
        Ok(())
    }

    pub(super) fn ask_keyframe(&self, who: &str, track: VideoTrack) -> Result<(), MediaError> {
        let mut state = self.state.lock().unwrap();
        if let Some(link) = &state.find(who)?.link {
            link.wait_key(track);
        }
        Ok(())
    }

    pub(super) fn set_activity(&self, talking: bool, viewing: &[String]) -> Result<(), MediaError> {
        // O que passa do limite só deixa de aparecer pros outros como visto por mim.
        let viewing = viewing
            .iter()
            .take(MAX_VIEWING)
            .map(|id| PublicKey::from_z32(id).map(|key| *key.as_bytes()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| MediaError::NotHere)?;
        let mut state = self.state.lock().unwrap();
        if state.activity != (talking, viewing.clone()) {
            state.activity = (talking, viewing);
            for link in state.links() {
                link.say_activity(state.activity.0, state.activity.1.clone());
            }
        }
        Ok(())
    }

    pub(super) fn toss_jambo(&self, hit: &Hit) -> Result<(), MediaError> {
        let at = PublicKey::from_z32(&hit.at).map_err(|_| MediaError::NotHere)?;
        if ![hit.x, hit.y].iter().all(|v| (0.0..=1.0).contains(v)) {
            return Err(MediaError::OutOfLimits);
        }
        for link in self.state.lock().unwrap().links() {
            link.say_jambo(Control::Jambo {
                at: *at.as_bytes(),
                on: hit.on,
                x: hit.x,
                y: hit.y,
            });
        }
        Ok(())
    }

    pub(super) fn retry(&self, who: &str) -> Result<(), MediaError> {
        let mut state = self.state.lock().unwrap();
        state.find(who)?.retry.notify_one();
        Ok(())
    }

    // O que chegou de uma pessoa.

    pub(super) fn wanted(&self, link: &Link, camera: bool, screen: bool) {
        self.emit(MediaEvent::Wants {
            who: link.who.clone(),
            camera,
            screen,
        });
        self.ask_keys();
    }

    pub(super) fn sending(&self, link: &Link, sending: control::Sending) {
        self.emit(MediaEvent::Sending {
            who: link.who.clone(),
            sending: Sending {
                voice: sending.voice.is_some(),
                camera: sending.camera.is_some(),
                screen: sending.screen.is_some(),
                screen_sound: sending.screen_sound.is_some(),
            },
        });
    }

    pub(super) fn activity(&self, link: &Link, talking: bool, viewing: &[[u8; 32]]) {
        let viewing = viewing.iter().filter_map(id_of).collect();
        self.emit(MediaEvent::Activity {
            who: link.who.clone(),
            talking,
            viewing,
        });
    }

    pub(super) fn jambo(&self, link: &Link, at: [u8; 32], on: VideoTrack, x: f32, y: f32) {
        if let Some(at) = id_of(&at) {
            self.emit(MediaEvent::Jambo {
                who: link.who.clone(),
                hit: Hit { at, on, x, y },
            });
        }
    }

    /// A vez desta pessoa na primeira procura do caminho direto. Os dois lados fazem a mesma conta.
    fn slot(&self, who: &[u8; 32]) -> u32 {
        let me = self.endpoint.id();
        let state = self.state.lock().unwrap();
        let place = |key: &[u8; 32]| {
            let all = state.people.keys().chain([&me]);
            all.filter(|other| other.as_bytes() < key).count()
        };
        slot_of(place(me.as_bytes()), place(who), state.people.len() + 1)
    }

    /// Pede ao app os quadros-chave que faltam, juntando os pedidos.
    /// Sai vídeo daqui pra mais alguém além desta conexão.
    pub(super) fn others_get_video(&self, link: &Link) -> bool {
        let state = self.state.lock().unwrap();
        let mut others = state.links().filter(|other| other.key() != link.key());
        others.any(|other| other.sends_video())
    }

    pub(super) fn ask_keys(&self) {
        let mut asks = Vec::new();
        {
            let mut state = self.state.lock().unwrap();
            let now = Instant::now();
            for track in VIDEO {
                for layer in [Layer::Good, Layer::Light] {
                    let recent = state.asked_key[track as usize][layer as usize]
                        .is_some_and(|at| now.saturating_duration_since(at) < KEY_EVERY);
                    if !recent && state.links().any(|l| l.needs_key(track) == Some(layer)) {
                        state.asked_key[track as usize][layer as usize] = Some(now);
                        asks.push(MediaEvent::NeedKeyframe { track, layer });
                    }
                }
            }
        }
        for ask in asks {
            self.emit(ask);
        }
    }

    // O estado de cada pessoa.

    fn view(&self, person: &Person) -> LinkView {
        let link = person.link.as_ref();
        let numbers = link.map(|l| l.numbers());
        let state = match (link, numbers) {
            (Some(link), _) if link.silent(self.now_us()) > self.timing.quiet => {
                LinkState::Reconnecting
            }
            (_, Some(numbers)) if numbers.relayed => LinkState::Relayed,
            (_, Some(_)) => LinkState::Direct,
            _ => person.state,
        };
        let [wants_camera, wants_screen] = link.map_or([false; 2], |l| l.they_want());
        let ms = |d: Option<Duration>| d.map(|d| d.as_millis().min(u32::MAX.into()) as u32);
        LinkView {
            who: person.who.clone(),
            state,
            same_network: state == LinkState::Direct && numbers.is_some_and(|n| n.nearby),
            secs: person.since.elapsed().as_secs().min(u32::MAX.into()) as u32,
            held: person.gone,
            attempts: person.attempts,
            bandwidth_bps: link.and_then(|l| l.bandwidth()),
            bandwidth_is_floor: link.is_some_and(|l| l.bandwidth_is_floor()),
            rtt_ms: ms(numbers.and_then(|n| n.rtt)),
            queue_ms: ms(numbers.and_then(|n| n.queue_out)),
            jitter_ms: ms(link.and_then(|l| l.jitter())),
            loss_in: numbers.and_then(|n| n.loss_in).map(|l| l as f32),
            loss_out: numbers.and_then(|n| n.loss_out).map(|l| l as f32),
            wants_camera,
            wants_screen,
        }
    }

    pub(super) fn views(&self) -> Vec<LinkView> {
        let state = self.state.lock().unwrap();
        let mut views: Vec<_> = state.people.values().map(|p| self.view(p)).collect();
        views.sort_by(|a, b| a.who.cmp(&b.who));
        views
    }

    /// Conta as mudanças de estado. Os números o app pergunta.
    fn show(&self) {
        let mut news = Vec::new();
        {
            let mut state = self.state.lock().unwrap();
            for person in state.people.values_mut() {
                let mut view = self.view(person);
                let before = person.shown.replace(view.state);
                if before == Some(view.state) {
                    continue;
                }
                if before.is_some() {
                    person.since = Instant::now();
                    view.secs = 0;
                }
                news.push(MediaEvent::Link(view));
            }
        }
        for event in news {
            self.emit(event);
        }
    }

    /// Solta quem sumiu da presença e está sem mídia faz tempo.
    fn let_go(&self) {
        let gone: Vec<Person> = {
            let mut state = self.state.lock().unwrap();
            let lost = |p: &Person| {
                let up = p
                    .link
                    .as_ref()
                    .is_some_and(|l| l.silent(self.now_us()) <= self.timing.hold);
                let recent = p
                    .last_up
                    .is_some_and(|at| p.link.is_none() && at.elapsed() < self.timing.hold);
                p.gone && !up && !recent
            };
            let keys: Vec<PublicKey> = state
                .people
                .iter()
                .filter(|(_, p)| lost(p))
                .map(|(key, _)| *key)
                .collect();
            keys.iter()
                .filter_map(|key| state.people.remove(key))
                .collect()
        };
        for person in gone {
            self.leave(person);
        }
    }

    fn set_state(&self, key: &PublicKey, change: LinkState, attempts: u32) {
        if let Some(person) = self.state.lock().unwrap().people.get_mut(key) {
            person.state = change;
            person.attempts = attempts;
        }
        self.show();
    }

    /// A conexão com essa pessoa está de pé. `None` se ela saiu nesse meio tempo.
    fn up(&self, key: &PublicKey, conn: &Connection, hello: &Hello) -> Option<Arc<Link>> {
        let (link, was_up) = {
            let mut state = self.state.lock().unwrap();
            // Quem recebe não sabe de onde a outra conexão parou: a sequência recomeça, e a
            // época nova conta isso.
            let epoch = state.next_epoch();
            let epochs = Epochs {
                sound: state.sound.map(|on| on.then_some(epoch)),
                video: state.video.map(|on| on.then_some(epoch)),
            };
            let serve = state.serve(key);
            let (talking, viewing) = state.activity.clone();
            let person = state.people.get_mut(key)?;
            person.epochs = epochs;
            let link = Link::new(
                person.who.clone(),
                *key.as_bytes(),
                conn.clone(),
                hello,
                self.now_us(),
            );
            for track in VIDEO {
                let layer = serve.video[track as usize];
                link.set_lane(track, |lane| lane.2 = layer);
            }
            link.set_epochs(epochs);
            link.say_want(person.want);
            link.say_activity(talking, viewing);
            let link = Arc::new(link);
            let old = person.link.replace(link.clone());
            person.attempts = 0;
            if let Some(old) = &old {
                old.retire();
                old.close(code::REPLACED, Down::Failed(LinkFailure::ClosedThere));
            }
            (link, old.is_some())
        };
        if !was_up {
            self.emit(MediaEvent::Up {
                who: link.who.clone(),
            });
        }
        self.show();
        Some(link)
    }

    fn down(&self, key: &PublicKey, why: Down) {
        let who = {
            let mut state = self.state.lock().unwrap();
            let Some(person) = state.people.get_mut(key) else {
                return;
            };
            if let Some(link) = person.link.take() {
                self.discard(&link);
            }
            person.last_up = Some(Instant::now());
            person.state = LinkState::Reconnecting;
            person.who.clone()
        };
        self.emit(MediaEvent::Down { who, why });
        self.show();
    }

    /// O app dela não aceita esta mídia. Quem precisa atualizar é o do número menor.
    fn refused_as_old(&self, key: &PublicKey) -> LinkState {
        let mut state = self.state.lock().unwrap();
        let Some(seen) = state.seen.get_mut(key) else {
            return LinkState::NeedsUpdate;
        };
        seen.refused = true;
        if seen.version.is_some_and(|theirs| theirs > VERSION) {
            LinkState::MineIsOld
        } else {
            LinkState::NeedsUpdate
        }
    }

    fn hello(&self) -> Control {
        let mut abilities = vec![(ABILITY_MEDIA, VERSION), (ABILITY_RUN, self.run)];
        if self.opener.is_some() {
            abilities.push((ABILITY_SIDE, 1));
        }
        Control::Hello(Hello { abilities })
    }
}

fn id_of(bytes: &[u8; 32]) -> Option<String> {
    PublicKey::from_bytes(bytes).ok().map(|key| key.to_z32())
}

/// O que se repete pra todas as conexões, até o nó sumir.
async fn housekeeping(shared: Weak<Shared>) {
    loop {
        tokio::time::sleep(TICK).await;
        let Some(shared) = shared.upgrade() else {
            return;
        };
        shared.let_go();
        shared.ask_keys();
        shared.show();
    }
}

/// Atende as conexões de mídia que os outros abrem.
#[derive(Debug, Clone)]
pub(crate) struct Protocol(Arc<Shared>);

impl ProtocolHandler for Protocol {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        self.0.answer(conn).await;
        Ok(())
    }

    async fn shutdown(&self) {
        self.0.close();
        self.0.close_sides().await;
    }
}

impl Shared {
    /// Entrega uma conexão por porta nova pra quem cuida da pessoa.
    pub(super) fn hand(&self, key: &[u8; 32], call: Call) {
        let place = PublicKey::from_bytes(key).ok().and_then(|key| {
            let state = self.state.lock().unwrap();
            state.people.get(&key).map(|p| p.incoming.clone())
        });
        let refused = match place {
            Some(place) => place.try_send(call).map_err(|full| full.into_inner()).err(),
            None => Some(call),
        };
        if let Some(call) = refused {
            call.conn.close(code::BUSY.into(), b"");
        }
    }

    /// Entrega a conexão pra quem cuida da pessoa. A conexão pode chegar antes da presença:
    /// aí espera um pouco.
    async fn answer(&self, conn: Connection) {
        let key = conn.remote_id();
        self.until_linked(key.as_bytes()).await;
        let refuse = |code: u32| conn.close(code.into(), b"");
        let mut changed = self.changed.subscribe();
        let place = {
            let state = self.state.lock().unwrap();
            if state.closed {
                return refuse(code::LEFT);
            }
            if !state.enabled {
                return refuse(code::OFF);
            }
            state.people.get(&key).map(|p| p.incoming.clone())
        };
        if let Some(place) = place {
            answer_in(&place, conn);
            return;
        }

        // Uma vaga por pessoa: se ela ligar de novo, vale a mais nova.
        let ticket = {
            let mut waiting = self.waiting.lock().unwrap();
            if waiting.len() >= MAX_WAITING && !waiting.contains_key(&key) {
                tracing::warn!("conexões demais esperando a presença, recusando");
                return refuse(code::BUSY);
            }
            let ticket = waiting.entry(key).or_insert(0);
            *ticket = ticket.wrapping_add(1);
            *ticket
        };
        let deadline = tokio::time::Instant::now() + self.timing.presence;
        let place = loop {
            tokio::select! {
                _ = tokio::time::sleep_until(deadline) => break Err(code::NOT_SEEN),
                _ = conn.closed() => break Err(code::LEFT),
                moved = changed.changed() => if moved.is_err() {
                    break Err(code::LEFT);
                }
            }
            if self.waiting.lock().unwrap().get(&key) != Some(&ticket) {
                break Err(code::REPLACED);
            }
            let state = self.state.lock().unwrap();
            if state.closed {
                break Err(code::LEFT);
            }
            if let Some(person) = state.people.get(&key) {
                break Ok(person.incoming.clone());
            }
        };
        {
            let mut waiting = self.waiting.lock().unwrap();
            if waiting.get(&key) == Some(&ticket) {
                waiting.remove(&key);
            }
        }
        match place {
            Ok(place) => answer_in(&place, conn),
            Err(code) => refuse(code),
        }
    }
}

/// Entrega uma conexão que a pessoa abriu.
fn answer_in(place: &mpsc::Sender<Call>, conn: Connection) {
    let call = Call {
        conn,
        mine: false,
        side: false,
    };
    if let Err(full) = place.try_send(call) {
        full.into_inner().conn.close(code::BUSY.into(), b"");
    }
}

/// Uma conexão pronta pra ser usada: os dois lados já se apresentaram.
struct Ready {
    conn: Connection,
    send: SendStream,
    recv: RecvStream,
    hello: Hello,
    /// Fui eu que liguei.
    mine: bool,
    /// Veio por uma porta nova, e só se apresenta quem achou o caminho direto.
    side: bool,
}

/// Por que uma tentativa não deu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Miss {
    /// O app da pessoa não conhece esta mídia.
    Outdated,
    /// Já há outra conexão valendo.
    Duplicate,
    Failed(LinkFailure),
}

impl Miss {
    fn from_connection(error: &ConnectionError) -> Self {
        let no_protocol = TransportErrorCode::crypto(120);
        match error {
            ConnectionError::ConnectionClosed(close) if close.error_code == no_protocol => {
                Self::Outdated
            }
            ConnectionError::TransportError(error) if error.code == no_protocol => Self::Outdated,
            ConnectionError::ApplicationClosed(close) => {
                let is = |code: u32| close.error_code == VarInt::from(code);
                if is(code::OFF) {
                    // O programa dela não usa esta mídia. Quem fecha o app manda `LEFT`.
                    Self::Outdated
                } else if is(code::TWIN) {
                    Self::Failed(LinkFailure::OpenElsewhere)
                } else if is(code::DUPLICATE) || is(code::REPLACED) {
                    Self::Duplicate
                } else if is(code::NOT_SEEN) {
                    Self::Failed(LinkFailure::NotSeen)
                } else if is(code::GARBAGE) {
                    Self::Failed(LinkFailure::Refused)
                } else {
                    Self::Failed(LinkFailure::ClosedThere)
                }
            }
            _ => Self::Failed(LinkFailure::Unreachable),
        }
    }

    fn from_connect(error: &ConnectError) -> Self {
        match error {
            ConnectError::Connection { source, .. }
            | ConnectError::Connecting {
                source: ConnectingError::ConnectionError { source, .. },
                ..
            } => Self::from_connection(source),
            _ => Self::Failed(LinkFailure::Unreachable),
        }
    }

    /// A conversa parou no meio da apresentação.
    fn from_talk(conn: &Connection, broken: Broken) -> Self {
        match (conn.close_reason(), broken) {
            (Some(error), _) => Self::from_connection(&error),
            (None, Broken::Garbage) => Self::Failed(LinkFailure::BadData),
            (None, Broken::Closed) => Self::Failed(LinkFailure::ClosedThere),
        }
    }
}

/// Lê uma mensagem da apresentação, com prazo.
async fn expect(
    conn: &Connection,
    recv: &mut RecvStream,
    limit: Duration,
) -> Result<Control, Miss> {
    let bytes = tokio::time::timeout(limit, control::read(recv))
        .await
        .map_err(|_| Miss::Failed(LinkFailure::NotSeen))?
        .map_err(|broken| Miss::from_talk(conn, broken))?;
    match control::decode(&bytes) {
        Ok(Some(message)) => Ok(message),
        _ => Err(Miss::Failed(LinkFailure::BadData)),
    }
}

/// Se apresenta numa conexão. Quem não decide espera ouvir que é ela que vale.
async fn introduce(shared: Arc<Shared>, call: Call, decides: bool) -> Result<Ready, Miss> {
    let Call { conn, mine, side } = call;
    let lost = |error: ConnectionError| Miss::from_connection(&error);
    // O outro lado pode estar esperando a presença me confirmar.
    let limit = shared.timing.presence + shared.timing.dial;
    let hello = shared.hello();
    let (mut send, mut recv) = if mine {
        conn.open_bi().await.map_err(lost)?
    } else {
        tokio::time::timeout(limit, conn.accept_bi())
            .await
            .map_err(|_| Miss::Failed(LinkFailure::Silent))?
            .map_err(lost)?
    };
    let _ = send.set_priority(CONTROL_PRIORITY);
    control::write(&mut send, &hello)
        .await
        .map_err(|broken| Miss::from_talk(&conn, broken))?;
    let Control::Hello(hello) = expect(&conn, &mut recv, limit).await? else {
        return Err(Miss::Failed(LinkFailure::BadData));
    };
    if !decides {
        match expect(&conn, &mut recv, limit).await? {
            Control::Welcome => {}
            _ => return Err(Miss::Failed(LinkFailure::BadData)),
        }
    }
    Ok(Ready {
        conn,
        send,
        recv,
        hello,
        mine,
        side,
    })
}

async fn dial(shared: Arc<Shared>, key: PublicKey, decides: bool) -> Result<Ready, Miss> {
    if shared.is_cut(key.as_bytes()) {
        tokio::time::sleep(shared.timing.dial).await;
        return Err(Miss::Failed(LinkFailure::Unreachable));
    }
    let conn = tokio::time::timeout(shared.timing.dial, shared.endpoint.connect(key, ALPN))
        .await
        .map_err(|_| Miss::Failed(LinkFailure::Unreachable))?
        .map_err(|error| {
            tracing::debug!("não consegui ligar: {error:?}");
            Miss::from_connect(&error)
        })?;
    let call = Call {
        conn,
        mine: true,
        side: false,
    };
    introduce(shared, call, decides).await
}

/// A conexão que está valendo.
struct Live {
    link: Arc<Link>,
    mine: bool,
    side: bool,
    task: Task<Down>,
}

async fn ended(live: &mut Option<Live>) -> Down {
    match live {
        Some(live) => (&mut live.task.0)
            .await
            .unwrap_or(Down::Failed(LinkFailure::Silent)),
        None => std::future::pending().await,
    }
}

/// Num canal com `people` pessoas, uma vez pra cada dupla, sem que ninguém esteja em duas ao mesmo
/// tempo. Só com dois não há o que separar.
fn slot_of(mine: usize, theirs: usize, people: usize) -> u32 {
    if people > 2 {
        ((mine + theirs) % people) as u32
    } else {
        0
    }
}

/// Cuida da conexão com uma pessoa enquanto ela está no canal. Para quando a tarefa é
/// abortada, em [`Shared::leave`].
async fn attend(
    shared: Arc<Shared>,
    key: PublicKey,
    who: Arc<str>,
    mut calls: mpsc::Receiver<Call>,
    retry: Arc<Notify>,
) {
    let timing = shared.timing;
    let decides = shared.me.as_str() < &*who;
    let soon = if decides {
        Duration::ZERO
    } else {
        timing.other_first
    };
    let after = |wait: Duration| tokio::time::Instant::now() + wait;

    let mut talks: JoinSet<(bool, Result<Ready, Miss>)> = JoinSet::new();
    let mut dialing: Option<AbortHandle> = None;
    let mut live: Option<Live> = None;
    let mut dial_at = after(soon);
    let mut attempts = 0;
    let mut banned: Option<Instant> = None;
    // As aberturas do app dela que já deram lugar a outra. Se uma volta com a outra ainda de
    // pé, são dois PCs com a mesma identidade, e não alguém que reabriu o app.
    let mut past_runs: VecDeque<Option<u32>> = VecDeque::new();
    let mut redialed: Option<Instant> = None;
    // Quantas vezes já refiz a ligação só pra ter reserva.
    let mut refreshed = 0;
    let mut detours = Detours::default();
    // O outro lado trocou de conexão: o aviso de qual vale chega logo depois.
    let mut swapping: Option<(tokio::time::Instant, Down)> = None;

    loop {
        let watched = live.as_ref().map(|l| l.link.clone());
        // Refazer a ligação de uma porta nova levaria a conversa de volta pra de sempre.
        let spare_of = live.as_ref().filter(|l| !l.side).map(|l| l.link.clone());
        let detoured = watched.clone();
        tokio::select! {
            _ = tokio::time::sleep_until(dial_at), if live.is_none() && dialing.is_none() => {
                let call = dial(shared.clone(), key, decides);
                dialing = Some(talks.spawn(async move { (true, call.await) }));
            }
            // O caminho morreu, mas há outro: liga de novo sem largar esta.
            _ = stalled(&shared, watched, redialed, decides), if dialing.is_none() => {
                tracing::info!(com = %short_id(&who), "o caminho parou, ligando por outro");
                redialed = Some(Instant::now());
                let call = dial(shared.clone(), key, decides);
                dialing = Some(talks.spawn(async move { (true, call.await) }));
            }
            // Sem caminho de reserva, uma queda do direto custaria a conversa.
            _ = unprotected(&shared, spare_of, decides, refreshed), if dialing.is_none() => {
                tracing::info!(com = %short_id(&who), "refazendo a ligação pra ter um caminho de reserva");
                refreshed += 1;
                let call = dial(shared.clone(), key, decides);
                dialing = Some(talks.spawn(async move { (true, call.await) }));
            }
            // Não acaba nunca: procura o caminho direto ao lado da conversa, sem mexer nela.
            _ = seek_direct(&shared, detoured, decides, &mut detours) => {}
            Some(call) = calls.recv() => {
                let blocked = banned.is_some_and(|at| at.elapsed() < timing.banned);
                if blocked || talks.len() >= 4 {
                    let code = if blocked { code::GARBAGE } else { code::BUSY };
                    call.conn.close(code.into(), b"");
                    continue;
                }
                let talk = introduce(shared.clone(), call, decides);
                talks.spawn(async move { (false, talk.await) });
            }
            Some(done) = talks.join_next(), if !talks.is_empty() => {
                // Uma tentativa cancelada não conta.
                let Ok((mine, result)) = done else { continue };
                if mine {
                    dialing = None;
                }
                match result {
                    Ok(ready) => {
                        let run = ready.hello.get(ABILITY_RUN);
                        let other = live.as_ref().map(|l| l.link.run).filter(|now| *now != run);
                        if other.is_some() && past_runs.contains(&run) {
                            tracing::warn!(com = %short_id(&who), "a mesma identidade está aberta em dois PCs");
                            ready.conn.close(code::TWIN.into(), b"");
                            shared.emit(MediaEvent::OpenTwice { who: who.clone() });
                            continue;
                        }
                        if decides && live.as_ref().is_some_and(|l| keeps(&shared, l, &ready)) {
                            ready.conn.close(code::DUPLICATE.into(), b"");
                            continue;
                        }
                        past_runs.retain(|past| *past != run);
                        past_runs.extend(other);
                        if past_runs.len() > 8 {
                            past_runs.pop_front();
                        }
                        let Some(link) = shared.up(&key, &ready.conn, &ready.hello) else {
                            return;
                        };
                        let run = link::run(
                            shared.clone(),
                            link.clone(),
                            ready.send,
                            ready.recv,
                            decides,
                        );
                        live = Some(Live { link, mine: ready.mine, side: ready.side, task: Task(tokio::spawn(run)) });
                        if let Some(call) = dialing.take() {
                            call.abort();
                        }
                        attempts = 0;
                        swapping = None;
                    }
                    Err(_) if live.is_some() => {}
                    // A minha ligação ainda está de pé: ela decide.
                    Err(_) if !mine && dialing.is_some() => {}
                    Err(Miss::Outdated) => {
                        let state = shared.refused_as_old(&key);
                        shared.set_state(&key, state, attempts);
                        dial_at = after(timing.outdated);
                    }
                    Err(Miss::Duplicate) => dial_at = after(timing.other_first),
                    Err(Miss::Failed(why)) => {
                        attempts += 1;
                        tracing::info!(com = %short_id(&who), tentativa = attempts, "não conectou: {why}");
                        let elsewhere = why == LinkFailure::OpenElsewhere;
                        // Foi o outro PC que tomou o lugar: não há troca pra esperar.
                        if elsewhere && swapping.take().is_some() {
                            shared.down(&key, Down::Failed(why));
                        }
                        if elsewhere || attempts >= FAILED_AFTER {
                            shared.set_state(&key, LinkState::Failed(why), attempts);
                        } else {
                            shared.count_attempt(&key, attempts);
                        }
                        dial_at = after(if elsewhere {
                            timing.outdated
                        } else {
                            backoff(timing, attempts)
                        });
                    }
                }
            }
            why = ended(&mut live) => {
                let swapped = live.take().is_some_and(|l| was_replaced(&l.link.conn));
                if swapped {
                    swapping = Some((after(Duration::from_secs(1)), why));
                    dial_at = after(timing.other_first);
                    continue;
                }
                tracing::info!(com = %short_id(&who), "a mídia caiu: {why:?}");
                shared.down(&key, why);
                dial_at = after(match why {
                    // A presença ainda não contou que a pessoa saiu, ou ela já voltou.
                    Down::Left => soon.max(Duration::from_secs(1)),
                    Down::Failed(LinkFailure::BadData) => {
                        banned = Some(Instant::now());
                        attempts = FAILED_AFTER;
                        shared.set_state(&key, LinkState::Failed(LinkFailure::BadData), attempts);
                        timing.banned
                    }
                    Down::Failed(LinkFailure::Refused) => {
                        attempts = FAILED_AFTER;
                        shared.set_state(&key, LinkState::Failed(LinkFailure::Refused), attempts);
                        timing.banned
                    }
                    Down::Failed(LinkFailure::OpenElsewhere) => {
                        let state = LinkState::Failed(LinkFailure::OpenElsewhere);
                        shared.set_state(&key, state, attempts);
                        timing.outdated
                    }
                    Down::Failed(_) => soon,
                });
            }
            why = swap_failed(swapping) => {
                swapping = None;
                shared.down(&key, why);
            }
            _ = retry.notified() => {
                attempts = 0;
                banned = None;
                if let Some(old) = live.take() {
                    let why = Down::Failed(LinkFailure::Retried);
                    old.link.close(code::AGAIN, why);
                    shared.down(&key, why);
                }
                if let Some(call) = dialing.take() {
                    call.abort();
                }
                shared.set_state(&key, LinkState::Connecting, 0);
                dial_at = after(Duration::ZERO);
            }
        }
    }
}

/// Espera uma conexão direta ficar um tempo sem caminho de reserva, com um intermediário à mão.
/// Acontece quando ela nasce antes de ele estar pronto: o iroh só o abre numa conexão nova.
async fn unprotected(shared: &Shared, live: Option<Arc<Link>>, decides: bool, tried: u32) {
    let Some(link) = live.filter(|_| decides && tried < MAX_REFRESH) else {
        return std::future::pending().await;
    };
    let wait = if tried == 0 { REFRESH } else { REFRESH * 10 };
    let mut since = Instant::now();
    loop {
        tokio::time::sleep(TICK).await;
        let relay = shared.endpoint.addr().relay_urls().next().is_some();
        let direct = !link.numbers().relayed && link.silent(shared.now_us()) < shared.timing.quiet;
        if !relay || !direct || link.has_spare() {
            since = Instant::now();
        } else if since.elapsed() >= wait {
            return;
        }
    }
}

/// As procuras do caminho direto com uma pessoa.
#[derive(Debug, Default)]
struct Detours {
    tried: u32,
    /// Os endereços públicos que este PC já teve.
    known: HashSet<IpAddr>,
}

impl Detours {
    /// Este PC ganhou um endereço público que não tinha: a rede é outra, e a conta recomeça.
    fn follow_network(&mut self, now: impl IntoIterator<Item = IpAddr>) {
        let first = self.known.is_empty();
        let before = self.known.len();
        self.known.extend(now);
        if !first && self.known.len() > before {
            self.tried = 0;
        }
    }

    /// A próxima procura é combinada com a outra pessoa?
    fn is_agreed(&self, decides: bool) -> bool {
        !decides || self.tried >= QUICK_DETOURS
    }

    /// A próxima procura é por uma porta nova? Uma em cada três segue combinada: ela registra se algo
    /// de um chega no outro (ADR 0028), e é o que explica quando a porta nova não resolve.
    fn opens_side(&self) -> bool {
        self.tried % 3 != 2
    }

    /// Já dá pra abrir uma porta nova? Os dois lados se revezam: só funciona quando abre quem tem o
    /// roteador que estranha, e não dá pra saber qual é.
    fn is_side_due(&self, waited: Duration, decides: bool, timing: &Timing) -> bool {
        let first = if decides {
            timing.detour
        } else {
            timing.detour * 5 / 2
        };
        waited >= (first * 2u32.pow(self.tried.min(8))).min(MAX_REST)
    }

    /// Já dá pra procurar, há tanto tempo no intermediário sem procurar? `calm`: há quanto o iroh
    /// deste PC não bate no roteador de ninguém.
    fn is_due(&self, waited: Duration, calm: Duration, decides: bool, timing: &Timing) -> bool {
        if !self.is_agreed(decides) {
            return waited >= timing.detour * 2u32.pow(self.tried);
        }
        // Com muita gente nunca fica calmo. A folga também tira a procura do compasso de um minuto
        // do iroh.
        let slack = timing.calm * 5 / 2;
        // Quem não decide espera um pouco mais: a vez passa de um lado pro outro, e os dois não batem
        // juntos.
        let (first, done) = if decides {
            (timing.calm, self.tried - QUICK_DETOURS)
        } else {
            (timing.calm * 5 / 4, self.tried)
        };
        let rest = (first * 2u32.pow(done.min(8))).min(MAX_REST);
        waited >= rest && (calm >= timing.calm || waited >= rest + slack)
    }
}

/// Enquanto a conversa passa pelo intermediário, procura o caminho direto de tempos em tempos.
async fn seek_direct(
    shared: &Arc<Shared>,
    live: Option<Arc<Link>>,
    decides: bool,
    detours: &mut Detours,
) {
    let Some(link) = live else {
        return std::future::pending().await;
    };
    let detour = shared.timing.detour;
    // Os dois sabem abrir porta nova.
    let sides = link.sides && shared.opener.is_some();
    let knocks = || shared.endpoint.metrics().socket.holepunch_attempts.get();
    let (mut known, mut calm) = (knocks(), Instant::now());
    let silent = || link.silent(shared.now_us()) >= shared.timing.quiet;
    // Desde quando está direto, desde quando está no intermediário sem procurar, e a última vez
    // que olhou a rede deste PC.
    let (mut direct, mut waited, mut looked) = (Instant::now(), Instant::now(), None);
    loop {
        tokio::time::sleep(TICK).await;
        let now = knocks();
        if now != known {
            (known, calm) = (now, Instant::now());
        }
        if silent() {
            (direct, waited) = (Instant::now(), Instant::now());
            continue;
        }
        if !link.numbers().relayed {
            waited = Instant::now();
            // Um direto que cai logo de novo não zera a espera.
            if direct.elapsed() >= detour * 6 {
                detours.tried = 0;
            }
            continue;
        }
        direct = Instant::now();
        if looked.is_none_or(|at: Instant| at.elapsed() >= LOOK) {
            looked = Some(Instant::now());
            detours.follow_network(link::public_addresses(&shared.endpoint));
        }
        // Quem acabou de entrar é procurado por todos os outros: a primeira vez de cada um sai um
        // pouco depois da do vizinho.
        let apart = if detours.tried == 0 {
            shared.timing.between / 4 * shared.slot(&link.key())
        } else {
            Duration::ZERO
        };
        let rested = waited.elapsed().saturating_sub(apart);
        let due = if sides {
            detours.is_side_due(rested, decides, &shared.timing)
        } else {
            detours.is_due(rested, calm.elapsed(), decides, &shared.timing)
        };
        if !due {
            continue;
        }
        // Quem sai do canal no meio larga a vez.
        let mut turn = shared.seeking.lock().await;
        if let Some(last) = *turn {
            tokio::time::sleep_until((last + shared.timing.between).into()).await;
        }
        // Enquanto esperava a vez, pode ter ido pro direto.
        if link.numbers().relayed && !silent() {
            *turn = Some(Instant::now());
            let agreed = detours.is_agreed(decides);
            let opens = sides && detours.opens_side();
            // Antes da espera: ela pode ser interrompida.
            detours.tried += 1;
            #[cfg(test)]
            let _noted = Search::begin(shared, &link);
            if opens {
                // Segue sozinha: a troca de conexão interrompe esta espera.
                tokio::spawn(side::host(shared.clone(), link.clone(), detours.tried));
                let start = Instant::now();
                while link.numbers().relayed && start.elapsed() < shared.timing.seeking {
                    tokio::time::sleep(TICK).await;
                }
            } else {
                knock(shared, &link, detours.tried, agreed).await;
            }
            waited = Instant::now();
        }
    }
}

/// Num teste, com quem foi uma procura, quando começou e quando acabou.
#[cfg(test)]
pub(super) type Searched = ([u8; 32], Instant, Option<Instant>);

/// Anota uma procura, também quando ela é interrompida.
#[cfg(test)]
struct Search<'a>(&'a Shared, usize);

#[cfg(test)]
impl<'a> Search<'a> {
    fn begin(shared: &'a Shared, link: &Link) -> Self {
        let mut all = shared.searches.lock().unwrap();
        all.push((link.key(), Instant::now(), None));
        Self(shared, all.len() - 1)
    }
}

#[cfg(test)]
impl Drop for Search<'_> {
    fn drop(&mut self) {
        self.0.searches.lock().unwrap()[self.1].2 = Some(Instant::now());
    }
}

/// Abre uma conexão à toa e fecha: é o que faz o iroh procurar o caminho direto na hora, pra todas
/// as que já existem com essa pessoa. Do outro lado ninguém se apresenta nela, e a conversa segue
/// na de sempre. `agreed`: antes, pede pra outra pessoa bater primeiro.
async fn knock(shared: &Shared, link: &Link, time: u32, agreed: bool) {
    let Ok(key) = PublicKey::from_bytes(&link.key()) else {
        return;
    };
    if shared.is_cut(key.as_bytes()) {
        return;
    }
    if agreed {
        link.ask_knock(link::doors(&shared.endpoint));
        tokio::time::sleep(KNOCK_AHEAD).await;
        link.try_doors(shared, None);
    }
    let start = Instant::now();
    let call = shared.endpoint.connect(key, ALPN);
    let conn = match tokio::time::timeout(shared.timing.dial, call).await {
        Ok(Ok(conn)) => conn,
        _ => {
            tracing::info!(com = %short_id(&link.who), vez = time, "não consegui procurar o caminho direto");
            return;
        }
    };
    let opened = Instant::now();
    while link.numbers().relayed
        && opened.elapsed() < shared.timing.seeking
        && conn.close_reason().is_none()
    {
        tokio::time::sleep(TICK).await;
    }
    conn.close(code::DUPLICATE.into(), b"");
    let (v4, v6): (Vec<_>, Vec<_>) = link::public_addresses(&shared.endpoint)
        .into_iter()
        .partition(IpAddr::is_ipv4);
    tracing::info!(
        com = %short_id(&link.who),
        vez = time,
        combinada = agreed,
        achou = !link.numbers().relayed,
        ms = start.elapsed().as_millis() as u64,
        // O que este PC tem pra oferecer, sem dizer qual é.
        publicos_ipv4 = v4.len(),
        publicos_ipv6 = v6.len(),
        procuras_do_iroh = shared.endpoint.metrics().socket.holepunch_attempts.get(),
        "procurei o caminho direto"
    );
}

/// Espera a conexão emudecer com outro caminho aberto. Quem decide tenta primeiro.
async fn stalled(
    shared: &Shared,
    live: Option<Arc<Link>>,
    redialed: Option<Instant>,
    decides: bool,
) {
    let Some(link) = live else {
        return std::future::pending().await;
    };
    let limit = if decides {
        shared.timing.stall
    } else {
        shared.timing.stall * 2
    };
    loop {
        tokio::time::sleep(TICK).await;
        let recent = redialed.is_some_and(|at| at.elapsed() < REDIAL_EVERY);
        if !recent && link.has_spare() && link.silent(shared.now_us()) > limit {
            return;
        }
    }
}

fn was_replaced(conn: &Connection) -> bool {
    matches!(conn.close_reason(), Some(ConnectionError::ApplicationClosed(close))
        if close.error_code == VarInt::from(code::REPLACED))
}

async fn swap_failed(swapping: Option<(tokio::time::Instant, Down)>) -> Down {
    match swapping {
        Some((until, why)) => {
            tokio::time::sleep_until(until).await;
            why
        }
        None => std::future::pending().await,
    }
}

/// A conexão de agora fica, e a que acabou de nascer é dispensada? Só quem tem o id menor
/// decide. Entre as duas, vale a que ele abriu; a mais nova ganha se a de agora emudeceu, se a
/// pessoa reabriu o app ou se ela achou o caminho direto por uma porta nova.
fn keeps(shared: &Shared, live: &Live, new: &Ready) -> bool {
    let same_run = live.link.run == new.hello.get(ABILITY_RUN);
    let alive = live.link.conn.close_reason().is_none()
        && live.link.silent(shared.now_us()) < Duration::from_millis(1_500);
    let better = new.side && live.link.numbers().relayed;
    same_run && alive && live.mine && !new.mine && !better
}

fn backoff(timing: Timing, attempts: u32) -> Duration {
    let doubled = 1u32 << attempts.saturating_sub(1).min(10);
    timing
        .retry_min
        .saturating_mul(doubled)
        .min(timing.retry_max)
}

impl Shared {
    fn count_attempt(&self, key: &PublicKey, attempts: u32) {
        if let Some(person) = self.state.lock().unwrap().people.get_mut(key) {
            person.attempts = attempts;
        }
    }
}

#[cfg(test)]
impl Shared {
    pub(super) fn link_with(&self, key: &PublicKey) -> Option<Arc<Link>> {
        self.state.lock().unwrap().people.get(key)?.link.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_procuras_se_espacam_e_nunca_param() {
        let waits = |decides, calm| {
            let mut detours = Detours::default();
            let mut waits = Vec::new();
            let mut waited = 0;
            for _ in 0..3_000 {
                waited += 1;
                let rested = Duration::from_secs(waited);
                if detours.is_due(rested, calm, decides, &Timing::default()) {
                    detours.tried += 1;
                    waits.push(waited);
                    waited = 0;
                }
            }
            waits
        };
        let (calm, busy) = (Duration::from_secs(42), Duration::from_secs(41));
        assert_eq!(waits(true, calm)[..8], [5, 10, 42, 84, 168, 336, 600, 600]);
        assert_eq!(waits(false, calm)[..6], [53, 105, 210, 420, 600, 600]);
        // Com o iroh batendo o tempo todo, demora mais, mas vai.
        assert_eq!(waits(true, busy)[..5], [5, 10, 147, 189, 273]);
        assert_eq!(waits(false, busy)[..3], [158, 210, 315]);
    }

    #[test]
    fn so_uma_rede_nova_recomeca_a_conta() {
        let ip = |n: u8| IpAddr::from([203, 0, 113, n]);
        let mut detours = Detours::default();
        let mut after = |ips: &[u8]| {
            detours.tried = 6;
            detours.follow_network(ips.iter().map(|n| ip(*n)));
            detours.tried
        };
        assert_eq!(after(&[]), 6);
        assert_eq!(after(&[1]), 6, "a primeira que se conhece não é troca");
        assert_eq!(after(&[]), 6, "um endereço que sumiu por um tempo");
        assert_eq!(after(&[1]), 6, "e voltou");
        assert_eq!(after(&[2]), 0);
    }

    #[test]
    fn ninguem_e_de_duas_duplas_na_mesma_vez() {
        assert_eq!(slot_of(0, 1, 2), 0, "só com dois não se espera à toa");
        for people in 3..=12 {
            for me in 0..people {
                let others = (0..people).filter(|other| *other != me);
                let slots: HashSet<_> = others.map(|other| slot_of(me, other, people)).collect();
                assert_eq!(slots.len(), people - 1);
                assert!(slots.iter().all(|slot| (*slot as usize) < people));
            }
        }
    }
}
