//! Um mundo de mentira em volta das regras: executa cada efeito com a demora e a falha que o
//! teste quiser, e devolve o acontecimento. Nenhum aparelho, som ou rede de verdade.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use jambo_core::{
    ChannelView, CheckState, CoreEvent, GroupView, MemberView, NetReport, NetStatus, ProfileView,
};

use crate::{settings::Prefs, storage::Loaded, *};

/// Quanto cada coisa demora, em ms. `None` nunca responde.
pub struct Ms {
    pub join: Option<u64>,
    pub mic: u64,
    pub chime: Option<u64>,
    pub key: Option<u64>,
    pub capture: Option<u64>,
}

#[derive(Default)]
pub struct Fail {
    pub join: Option<&'static str>,
    pub leave: bool,
    pub media: bool,
    pub form: Option<&'static str>,
    pub mic: Option<DeviceError>,
    pub out: Option<DeviceError>,
    /// A saída de som não abre nem falha.
    pub out_silent: bool,
    /// O microfone à parte não abre nem falha.
    pub test_stuck: bool,
    pub chime: bool,
    pub cam: Option<CaptureError>,
    pub screen: Option<CaptureError>,
    pub key: Option<KeyError>,
    pub release: bool,
    /// Ninguém responde à lista de aparelhos, à gravação nem à procura de versão.
    pub mute: bool,
}

pub struct World {
    pub app: App,
    now: Duration,
    queue: BTreeMap<(Duration, u64), Later>,
    seq: u64,
    /// O que aconteceu na chamada, em ordem.
    pub log: Vec<String>,
    /// Sons de interação.
    pub touches: Vec<Sound>,
    /// Todos os sons, com o volume de cada um.
    pub played: Vec<(Sound, f32)>,
    /// Todos os efeitos.
    pub effects: Vec<Effect>,
    pub ms: Ms,
    pub fail: Fail,
    pub silence: Option<Silence>,

    pub profile: ProfileView,
    channel: Option<String>,
    others: Vec<MemberView>,
    pub mic: Device,
    pub out: Device,
    /// Os microfones à parte, abertos ou abrindo.
    pub tests: BTreeSet<Ticket>,
    /// O `jambo-media` nasce mudo.
    transmit: bool,
    /// O número do último pedido de microfone, atendido ou não.
    mic_ask: u32,
    /// O `jambo-media` calou a voz por conta própria.
    stopped: bool,
    pub captures: BTreeSet<Ticket>,
    captures_opening: BTreeSet<Ticket>,
    pub key: Option<String>,
    /// Até quando a última ordem da tecla ocupa o Windows.
    key_busy: Option<Duration>,
    /// O dedo está mesmo na tecla.
    pub finger: bool,
    /// Ninguém da galera é ouvido.
    pub silent: bool,
    /// A internet de cada ligação, em bits por segundo.
    net: BTreeMap<PeerId, f64>,
    devices: settings::Devices,
    pub told: BTreeMap<PeerId, PeerState>,
    pub sends: BTreeMap<PeerId, Sends>,
    pub gains: BTreeMap<(PeerId, SoundOf), f32>,
    pub cleaned: BTreeMap<PeerId, bool>,
    pub encode: BTreeMap<Video, (Option<Encoding>, Option<Encoding>)>,
    pub saved: Option<settings::Saved>,
    node_busy: Option<(Ticket, Duration)>,
}

/// O microfone ou a saída, do jeito que o `jambo-media` cuida deles (`keeper.rs`). O encaixe
/// com o de verdade se prova em `encaixe.rs`.
pub struct Device {
    /// Os conectados. O primeiro é o padrão do Windows.
    pub plugged: Vec<String>,
    pub choice: Option<Option<String>>,
    /// O número do último pedido atendido.
    pub ask: u32,
    pub open: Option<String>,
    /// Já abriu alguma vez, e já contou que não há nenhum, desde a escolha.
    worked: bool,
    told: bool,
    /// Uma tentativa marcada antes de um pedido não vale depois dele.
    pub turn: u64,
}

impl Device {
    pub fn new(plugged: &[&str]) -> Self {
        Self {
            plugged: plugged.iter().map(|id| (*id).to_owned()).collect(),
            choice: None,
            ask: 0,
            open: None,
            worked: false,
            told: false,
            turn: 0,
        }
    }

    pub fn close(&mut self, ask: u32) {
        (self.choice, self.open, self.ask) = (None, None, ask);
        self.turn += 1;
    }

    pub fn opened(&mut self, id: String, by: OpenedBy) -> DeviceEvent {
        (self.worked, self.told) = (true, false);
        self.open = Some(id.clone());
        let (ask, name) = (self.ask, id);
        DeviceEvent::Opened { ask, name, by }
    }

    /// Chegou a vez de um pedido. O segundo valor: marcar outra tentativa.
    pub fn choose(
        &mut self,
        new: Option<String>,
        ask: u32,
        fail: Option<DeviceError>,
    ) -> (Option<DeviceEvent>, bool) {
        self.ask = ask;
        self.turn += 1;
        if self.open.is_none() {
            (self.choice, self.worked, self.told) = (Some(new), false, false);
            return self.attempt(fail);
        }
        let id = match &new {
            Some(id) => self.plugged.iter().find(|p| *p == id),
            None => self.plugged.first(),
        };
        let by = OpenedBy::Asked;
        let error = match (fail, id.cloned()) {
            (None, Some(id)) => {
                self.choice = Some(new);
                return (Some(self.opened(id, by)), false);
            }
            (fail, _) => fail.unwrap_or(DeviceError::Gone),
        };
        (Some(DeviceEvent::Refused { ask, by, error }), false)
    }

    /// Sem nenhum aberto, tenta abrir. O segundo valor: marcar outra.
    pub fn attempt(&mut self, fail: Option<DeviceError>) -> (Option<DeviceEvent>, bool) {
        let Some(choice) = self.choice.clone().filter(|_| self.open.is_none()) else {
            return (None, false);
        };
        let error = match (fail, self.plugged.first()) {
            (Some(error), _) => error,
            (None, None) => DeviceError::NoDevice,
            (None, Some(default)) => {
                let found = choice.as_ref().is_none_or(|id| self.plugged.contains(id));
                let by = match (found, self.worked) {
                    (false, _) => OpenedBy::Fallback,
                    (true, true) => OpenedBy::Recovered,
                    (true, false) => OpenedBy::Asked,
                };
                let id = choice.filter(|_| found).unwrap_or(default.clone());
                return (Some(self.opened(id, by)), false);
            }
        };
        // Logo depois de uma queda, a primeira falha não conta.
        if std::mem::take(&mut self.worked) || std::mem::replace(&mut self.told, true) {
            return (None, true);
        }
        let ask = self.ask;
        (Some(DeviceEvent::Missing { ask, error }), true)
    }

    /// Um que abre depois de uma queda, ou de não haver nenhum, espera a pessoa pedir.
    pub fn waits(&self) -> bool {
        self.open.is_none() && (self.worked || self.told)
    }

    /// A volta que olha se os aparelhos mudaram.
    pub fn look(&mut self, fail: Option<DeviceError>) -> Option<DeviceEvent> {
        let open = self.open.clone()?;
        let chosen = self.choice.clone()?;
        let back = chosen.filter(|id| self.plugged.contains(id));
        let by = if back.is_some() {
            OpenedBy::Back
        } else {
            OpenedBy::DefaultMoved
        };
        let wanted = back.or_else(|| self.plugged.first().cloned())?;
        if wanted == open {
            return None;
        }
        let ask = self.ask;
        Some(match fail {
            Some(error) => DeviceEvent::Refused { ask, by, error },
            None => self.opened(wanted, by),
        })
    }
}

/// O que está marcado pra acontecer.
enum Later {
    Event(Box<Event>),
    /// Uma tentativa de abrir o microfone, da vez com esse número.
    Mic(u64),
    /// Um pedido de microfone. Só vale se nenhum mais novo chegou: aqui, fechar é na hora.
    OpenMic {
        ask: u32,
        device: Option<String>,
    },
    /// O `jambo-core` mede as ligações uma vez por segundo.
    Measure,
}

pub fn person(id: &str, channel: Option<&str>) -> MemberView {
    MemberView {
        id: id.into(),
        name: id.into(),
        avatar: None,
        banner: None,
        motion: None,
        online: true,
        is_me: id == "eu",
        channel: channel.map(Into::into),
        mic: true,
        cam: false,
        screen: false,
    }
}

pub fn here(id: &str) -> MemberView {
    person(id, Some("geral"))
}

pub fn offline(id: &str) -> MemberView {
    MemberView {
        online: false,
        mic: false,
        ..person(id, None)
    }
}

/// Com a tela ligada.
pub fn live(id: &str) -> MemberView {
    MemberView {
        screen: true,
        ..here(id)
    }
}

pub fn device(id: &str) -> settings::Device {
    settings::Device {
        id: id.into(),
        name: format!("nome de {id}"),
    }
}

pub fn group(channels: &[&str]) -> GroupView {
    let channel = |id: &&str| ChannelView {
        id: (*id).into(),
        name: (*id).into(),
    };
    GroupView {
        name: "Grupo".into(),
        channels: channels.iter().map(channel).collect(),
    }
}

pub fn report() -> NetReport {
    NetReport {
        status: NetStatus::Connected,
        relay: CheckState::Ok,
        relay_url: None,
        dht: CheckState::Ok,
        dht_nodes: 10,
        clock: CheckState::Ok,
        clock_offset_secs: Some(0),
        neighbors: 1,
        reconnects: 0,
        retry_in_secs: None,
        last_error: None,
        surroundings: None,
    }
}

impl World {
    pub fn new() -> Self {
        Self::with(Prefs::default())
    }

    pub fn with(prefs: Prefs) -> Self {
        let mut loaded = Loaded::default();
        loaded.saved.prefs = prefs;
        Self::from(loaded)
    }

    pub fn from(loaded: Loaded) -> Self {
        let profile = ProfileView {
            id: "eu".into(),
            name: Some("eu".into()),
            avatar: None,
            banner: None,
            motion: None,
            group_code: Some("codigo-do-grupo".into()),
            groups: Vec::new(),
        };
        let mut world = Self::closed(loaded, profile.clone());
        world.on(Event::NodeReady {
            profile,
            group: group(&["geral", "jogos"]),
            members: vec![person("eu", None)],
            report: report(),
        });
        world.run(100);
        world.forget();
        world
    }

    /// O app abrindo, antes de o núcleo responder.
    pub fn closed(loaded: Loaded, profile: ProfileView) -> Self {
        let now = Duration::from_secs(1000);
        let (app, first) = App::new(loaded, "1.0.0", now);
        let mut world = Self {
            app,
            now,
            queue: BTreeMap::new(),
            seq: 0,
            log: Vec::new(),
            touches: Vec::new(),
            played: Vec::new(),
            effects: Vec::new(),
            ms: Ms {
                join: Some(1),
                mic: 10,
                chime: Some(700),
                key: Some(1),
                capture: Some(5),
            },
            fail: Fail::default(),
            silence: None,
            profile,
            channel: None,
            others: Vec::new(),
            mic: Device::new(&["padrão", "headset", "mesa"]),
            out: Device::new(&["alto-falante", "caixa", "fone"]),
            tests: BTreeSet::new(),
            transmit: false,
            mic_ask: 0,
            stopped: false,
            captures: BTreeSet::new(),
            captures_opening: BTreeSet::new(),
            key: None,
            key_busy: None,
            finger: false,
            silent: false,
            net: BTreeMap::new(),
            devices: settings::Devices::default(),
            told: BTreeMap::new(),
            sends: BTreeMap::new(),
            gains: BTreeMap::new(),
            cleaned: BTreeMap::new(),
            encode: BTreeMap::new(),
            saved: None,
            node_busy: None,
        };
        world.exec(first);
        world
    }

    pub fn now(&self) -> Duration {
        self.now
    }

    pub fn act(&mut self, action: Action) {
        let effects = self.app.act(action, self.now);
        self.exec(effects);
    }

    pub fn on(&mut self, event: Event) {
        match &event {
            Event::Key { down } => self.finger = *down,
            Event::Devices(devices) => self.devices.update(devices.clone()),
            _ => {}
        }
        let effects = self.app.on(event, self.now);
        self.exec(effects);
    }

    pub fn run(&mut self, ms: u64) {
        let end = self.now + Duration::from_millis(ms);
        loop {
            let event = self.queue.keys().next().copied();
            let event = event.filter(|(at, _)| *at <= end);
            let wake = self.app.next_wake().filter(|at| *at <= end);
            match (event, wake) {
                (Some(key), wake) if wake.is_none_or(|at| key.0 <= at) => {
                    self.now = key.0;
                    match self.queue.remove(&key) {
                        Some(Later::Event(event)) => self.deliver(*event),
                        Some(Later::Mic(turn)) if turn == self.mic.turn => self.try_mic(None),
                        Some(Later::OpenMic { ask, device }) if ask == self.mic_ask => {
                            self.try_mic(Some((device, ask)));
                        }
                        Some(Later::Measure) => self.measure_all(),
                        _ => {}
                    }
                }
                (_, Some(at)) => {
                    self.now = at;
                    let effects = self.app.tick(at);
                    self.exec(effects);
                }
                _ => break,
            }
        }
        self.now = end;
    }

    /// Esquece o que já aconteceu, pra conferir só o que vem.
    pub fn forget(&mut self) {
        self.log.clear();
        self.touches.clear();
        self.played.clear();
        self.effects.clear();
    }

    pub fn enter(&mut self) {
        self.enter_noisy();
        self.forget();
    }

    /// Entra sem esquecer o que aconteceu no caminho.
    pub fn enter_noisy(&mut self) {
        self.act(Action::Join("geral".into()));
        self.run(3000);
        assert_eq!(self.app.call.channel.as_deref(), Some("geral"));
    }

    /// Chega uma lista do núcleo.
    pub fn presence(&mut self, others: Vec<MemberView>) {
        self.others = others;
        self.announce();
    }

    fn announce(&mut self) {
        let me = person("eu", self.channel.as_deref());
        let list = std::iter::once(me).chain(self.others.clone()).collect();
        self.on(Event::Core(CoreEvent::Presence(list)));
    }

    /// As ligações com essas pessoas ficam de pé.
    pub fn up(&mut self, ids: &[&str]) {
        for id in ids {
            self.link(id, LinkState::Direct);
        }
    }

    pub fn link(&mut self, id: &str, state: LinkState) {
        self.on(Event::Link {
            id: id.into(),
            state,
            attempts: u32::from(!state.is_up()),
        });
    }

    /// A internet até essa pessoa é esta. Daqui em diante, cada segundo traz uma medida.
    pub fn internet(&mut self, id: &str, mbps: f64, relayed: bool) {
        let state = if relayed {
            LinkState::Relayed
        } else {
            LinkState::Direct
        };
        self.link(id, state);
        if self.net.is_empty() {
            self.put(1000, Later::Measure);
        }
        self.net.insert(id.into(), mbps * 1e6);
    }

    /// O que vai pra essa pessoa agora, em bits por segundo.
    pub fn cost(&self, id: &str) -> f64 {
        let sends = self.sends.get(id).copied().unwrap_or_default();
        let rate = |kind, level| {
            let (good, light) = self.encode.get(&kind).copied().unwrap_or_default();
            let encoding = match level {
                Level::Off => None,
                Level::Light => light,
                Level::Good => good,
            };
            encoding.map_or(0.0, |e| f64::from(e.bitrate))
        };
        let sound = if sends.screen_sound { 140e3 } else { 0.0 };
        50e3 + sound + rate(Video::Cam, sends.cam) + rate(Video::Screen, sends.screen)
    }

    /// Uma internet simples: passou do que cabe, faz fila. A de verdade está em `banda.rs`.
    fn measure_all(&mut self) {
        self.put(1000, Later::Measure);
        for (id, bps) in self.net.clone() {
            let queue = if self.cost(&id) > bps { 150.0 } else { 0.0 };
            let measure = Measure {
                up_bps: Some(bps as u64),
                rtt_ms: Some(30.0 + queue),
                queue_ms: Some(queue),
                loss: Some(0.0),
                ..Measure::default()
            };
            let numbers = links::LinkNumbers::default();
            self.on(Event::Measure {
                id,
                measure,
                numbers,
            });
        }
    }

    /// O que essa pessoa conta de si. Quer ver tudo.
    pub fn tells(&mut self, id: &str, talking: bool, viewing: &[&str]) {
        let state = PeerState {
            talking,
            viewing: viewing.iter().map(|s| (*s).to_owned()).collect(),
            wants_cam: true,
            wants_screen: true,
        };
        self.on(Event::Peer {
            id: id.into(),
            state,
        });
    }

    /// Puxaram o cabo do microfone em uso.
    pub fn lose_mic(&mut self) {
        let name = self.mic.open.take().unwrap();
        self.mic.plugged.retain(|id| *id != name);
        self.stopped = true;
        self.mic.turn += 1;
        self.later_mic(20);
        let (ask, error) = (self.mic.ask, DeviceError::Gone);
        self.on(Event::Mic(DeviceEvent::Lost { ask, name, error }));
    }

    /// Agora estes microfones estão conectados. O primeiro é o padrão.
    pub fn plug(&mut self, ids: &[&str]) {
        self.mic.plugged = ids.iter().map(|id| (*id).to_owned()).collect();
        if let Some(event) = self.mic.look(self.fail.mic.clone()) {
            self.on(Event::Mic(event));
        }
    }

    pub fn plug_out(&mut self, ids: &[&str]) {
        self.out.plugged = ids.iter().map(|id| (*id).to_owned()).collect();
        let open = self.out.open.clone();
        let event = match open.filter(|id| !self.out.plugged.contains(id)) {
            Some(name) => {
                self.out.open = None;
                let (ask, error) = (self.out.ask, DeviceError::Gone);
                self.on(Event::Speaker(DeviceEvent::Lost { ask, name, error }));
                match self.out.attempt(None) {
                    (None, true) => self.out.attempt(None).0, // A segunda falha conta.
                    (event, _) => event,
                }
            }
            None if self.out.open.is_none() => self.out.attempt(None).0,
            None => self.out.look(None),
        };
        if let Some(event) = event {
            self.on(Event::Speaker(event));
        }
    }

    fn try_mic(&mut self, order: Option<(Option<String>, u32)>) {
        let (was_open, fail) = (self.mic.open.is_some(), self.fail.mic.clone());
        let waits = order.is_none() && self.mic.waits();
        let (event, again) = match order {
            Some((device, ask)) => self.mic.choose(device, ask, fail),
            None => self.mic.attempt(fail),
        };
        if again {
            self.later_mic(1000);
        }
        let Some(event) = event else {
            return;
        };
        match &event {
            DeviceEvent::Opened { .. } if !was_open => {
                self.stopped |= waits;
                self.log.push("mic aberto".into());
            }
            DeviceEvent::Missing { .. } => self.stopped = true,
            _ => {}
        }
        self.on(Event::Mic(event));
    }

    fn later_mic(&mut self, ms: u64) {
        self.put(ms, Later::Mic(self.mic.turn));
    }

    pub fn share(&mut self) {
        self.act(Action::ToggleScreen);
        self.run(10);
        self.act(Action::ShareScreen {
            source: 1,
            sound: true,
        });
        self.run(100);
    }

    /// A galera te ouve agora.
    pub fn heard(&self) -> bool {
        self.transmit && !self.stopped && self.mic.open.is_some()
    }

    pub fn visible(&self) -> Vec<&str> {
        let people = self.app.in_channel("geral");
        people.iter().map(|m| m.id.as_str()).collect()
    }

    pub fn is_logged(&self, what: &str) -> bool {
        self.log.iter().any(|line| line == what)
    }

    pub fn logged(&self, start: &str) -> Vec<&str> {
        let lines = self.log.iter().map(String::as_str);
        lines.filter(|line| line.starts_with(start)).collect()
    }

    /// Essas coisas aconteceram, e nesta ordem.
    pub fn in_order(&self, what: &[&str]) {
        let at: Vec<_> = what
            .iter()
            .map(|w| self.log.iter().position(|line| line == w))
            .collect();
        let ok = at.iter().all(Option::is_some) && at.windows(2).all(|two| two[0] < two[1]);
        assert!(ok, "{what:?} fora de ordem em {:?}", self.log);
    }

    pub fn error(&self) -> &str {
        self.app.call.error.as_deref().unwrap_or_default()
    }

    pub fn alerts(&self) -> &[problems::ProblemId] {
        self.app.alerts().list()
    }

    fn later(&mut self, ms: Option<u64>, event: Event) {
        if let Some(ms) = ms {
            self.put(ms, Later::Event(Box::new(event)));
        }
    }

    fn put(&mut self, ms: u64, what: Later) {
        self.seq += 1;
        let at = self.now + Duration::from_millis(ms);
        self.queue.insert((at, self.seq), what);
    }

    /// O mundo muda um instante antes de as regras saberem.
    fn deliver(&mut self, event: Event) {
        match &event {
            Event::NodeDone { ticket, .. } => {
                self.node_busy.take_if(|(busy, _)| busy == ticket);
            }
            Event::MicTestOpened { ticket, result } => {
                if !self.tests.contains(ticket) {
                    return; // Desistiram dele.
                }
                if result.is_err() {
                    self.tests.remove(ticket);
                }
            }
            Event::CaptureOpened { ticket, .. } => {
                if !self.captures_opening.remove(ticket) {
                    return;
                }
                self.captures.insert(*ticket);
            }
            Event::CaptureFailed { ticket, .. } => {
                if !self.captures_opening.remove(ticket) {
                    return;
                }
            }
            Event::KeyHeld { .. } | Event::KeyReleased { .. } => self.key_busy = None,
            Event::SoundDone { .. } => self.log.push("tocou".into()),
            _ => {}
        }
        self.on(event);
    }

    fn exec(&mut self, effects: Vec<Effect>) {
        self.effects.extend(effects.iter().cloned());
        let is_open = |e: &Effect| matches!(e, Effect::OpenMic { .. });
        if let Some(at) = effects.iter().position(is_open) {
            let told = |e: &Effect| matches!(e, Effect::Transmit(_));
            assert!(effects[..at].iter().any(told), "abriu sem dizer se cala");
        }
        for effect in effects {
            self.exec_one(effect);
        }
        assert_eq!(self.silent, self.app.call.deafened);
        if self.app.call.channel.is_none() {
            assert!(!self.heard(), "no ar fora do canal: {:?}", self.effects);
        }
        if self.app.call.muted() {
            assert!(!self.heard(), "no ar estando mudo");
        }
    }

    fn exec_one(&mut self, effect: Effect) {
        match effect {
            Effect::Node { ticket, cmd } => self.node(ticket, cmd),
            Effect::Silence(on) => self.silent = on,
            Effect::Tell { to, state } => drop(self.told.insert(to, state)),
            Effect::Send { to, sends } => drop(self.sends.insert(to, sends)),
            Effect::Gain { id, of, gain } => drop(self.gains.insert((id, of), gain)),
            Effect::Clean { id, on } => drop(self.cleaned.insert(id, on)),
            Effect::OpenMic { ask, device } => {
                assert!(ask > self.mic_ask, "número repetido");
                self.mic_ask = ask;
                self.log.push("mic abrindo".into());
                self.put(self.ms.mic, Later::OpenMic { ask, device });
            }
            Effect::CloseMic { ask } => {
                assert!(ask > self.mic_ask, "número repetido");
                self.mic_ask = ask;
                if self.mic.open.is_some() {
                    self.log.push("mic fecha".into());
                }
                self.mic.close(ask);
            }
            Effect::ResumeMic => self.stopped = false,
            Effect::OpenMicTest { ticket, device, .. } => {
                self.tests.insert(ticket);
                if self.fail.test_stuck {
                    return;
                }
                let result = match self.fail.mic.clone() {
                    Some(error) => Err(error),
                    None => Ok(device.unwrap_or("padrão".into())),
                };
                self.later(Some(self.ms.mic), Event::MicTestOpened { ticket, result });
            }
            Effect::CloseMicTest(ticket) => {
                assert!(self.tests.remove(&ticket), "esse não está aberto");
            }
            Effect::TuneMicTest { ticket, .. } => assert!(self.tests.contains(&ticket)),
            Effect::OpenSpeaker { ask, device } => {
                let fail = self.fail.out.clone();
                if self.fail.out_silent {
                    return;
                }
                if let (Some(event), _) = self.out.choose(device, ask, fail) {
                    self.later(Some(5), Event::Speaker(event));
                }
            }
            Effect::CloseSpeaker { ask } => self.out.close(ask),
            Effect::Transmit(on) => self.transmit = on,
            Effect::Play {
                ticket,
                sound,
                volume,
                ..
            } => {
                self.played.push((sound, volume));
                if matches!(sound, Sound::Entered | Sound::Left) {
                    self.log.push(format!("toca {sound:?}"));
                } else {
                    self.touches.push(sound);
                }
                let result = if self.fail.chime {
                    Err("som".into())
                } else {
                    Ok(())
                };
                self.later(self.ms.chime, Event::SoundDone { ticket, result });
            }
            Effect::OpenCam { ticket, .. } => {
                self.capture(ticket, self.fail.cam.clone(), None);
            }
            Effect::OpenScreen { ticket, .. } => {
                self.capture(ticket, self.fail.screen.clone(), self.silence);
            }
            Effect::ListScreens => {
                let source = Source {
                    id: 1,
                    name: "Tela 1".into(),
                    is_window: false,
                };
                self.later(Some(1), Event::Screens(Ok(vec![source])));
            }
            Effect::CloseCapture(ticket) => {
                self.captures.remove(&ticket);
                self.captures_opening.remove(&ticket);
            }
            Effect::Encode {
                ticket,
                kind,
                good,
                light,
            } => {
                assert!(self.captures.contains(&ticket));
                self.encode.insert(kind, (good, light));
            }
            Effect::HoldKey { ticket, key } => {
                assert!(self.key.is_none(), "uma tecla por vez");
                self.take_key();
                let result = if let Some(error) = self.fail.key.clone() {
                    Err(error)
                } else {
                    self.key = Some(key);
                    Ok(())
                };
                self.later(self.ms.key, Event::KeyHeld { ticket, result });
            }
            Effect::ReleaseKey(ticket) => {
                self.take_key();
                self.key = None;
                let result = if self.fail.release {
                    Err("presa".into())
                } else {
                    Ok(())
                };
                self.later(self.ms.key, Event::KeyReleased { ticket, result });
            }
            Effect::CheckKey => {
                let down = self.finger;
                self.later(Some(1), Event::Key { down });
            }
            Effect::SaveSettings(saved) => {
                self.saved = Some(*saved);
                self.answer(Event::SettingsSaved(Ok(())));
            }
            Effect::ListDevices => self.answer(Event::Devices(self.devices.clone().into())),
            Effect::CheckUpdate => self.answer(Event::UpdateFound(Ok(None))),
            Effect::LogCall(moment, _) => self.log.push(format!("registro {moment:?}")),
            _ => {}
        }
    }

    fn answer(&mut self, event: Event) {
        let ms = (!self.fail.mute).then_some(1);
        self.later(ms, event);
    }

    fn take_key(&mut self) {
        let busy = self.key_busy.is_some_and(|until| self.now < until);
        assert!(!busy, "uma ordem da tecla por vez");
        self.key_busy = Some(self.now + Duration::from_secs(5));
    }

    fn capture(&mut self, ticket: Ticket, fail: Option<CaptureError>, silence: Option<Silence>) {
        self.captures_opening.insert(ticket);
        let event = match fail {
            Some(error) => Event::CaptureFailed { ticket, error },
            None => Event::CaptureOpened { ticket, silence },
        };
        self.later(self.ms.capture, event);
    }

    /// A captura parou lá fora.
    pub fn lose_capture(&mut self, ticket: Ticket, error: CaptureError) {
        self.captures.remove(&ticket);
        self.on(Event::CaptureLost { ticket, error });
    }

    fn node(&mut self, ticket: Ticket, cmd: NodeCmd) {
        let busy = self.node_busy.is_some_and(|(_, until)| self.now < until);
        assert!(!busy || cmd == NodeCmd::Leave, "um comando por vez");
        self.node_busy = Some((ticket, self.now + Duration::from_secs(20)));
        let ok = Ok(NodeReply::Done);
        let form = |reply| match self.fail.form {
            Some(why) => Err(why.to_owned()),
            None => Ok(reply),
        };
        let mut ms = Some(1);
        let result = match cmd {
            NodeCmd::Join(channel) => {
                self.log.push(format!("núcleo entra {channel}"));
                ms = self.ms.join;
                match self.fail.join {
                    Some(why) => Err(why.into()),
                    None => {
                        self.channel = Some(channel);
                        ok
                    }
                }
            }
            NodeCmd::Leave => {
                self.log.push("núcleo sai".into());
                self.channel = None;
                if self.fail.leave {
                    Err("sem rede".into())
                } else {
                    ok
                }
            }
            NodeCmd::Media { mic, .. } => {
                self.log.push(format!("mic {mic}"));
                if self.fail.media {
                    Err("sem rede".into())
                } else {
                    ok
                }
            }
            NodeCmd::SetCode(code) => {
                self.profile.group_code = Some(code);
                form(NodeReply::Profile(self.profile.clone()))
            }
            NodeCmd::ForgetGroup(code) => {
                self.profile.groups.retain(|g| g.code != code);
                form(NodeReply::Profile(self.profile.clone()))
            }
            NodeCmd::SaveProfile {
                name,
                avatar,
                banner,
                motion,
            } => {
                (self.profile.name, self.profile.avatar) = (Some(name), avatar);
                self.profile.banner = banner;
                self.profile.motion = motion;
                form(NodeReply::Profile(self.profile.clone()))
            }
            NodeCmd::CreateChannel(name) => form(NodeReply::Channel(name)),
            _ => form(NodeReply::Done),
        };
        let done = result.is_ok();
        self.later(ms, Event::NodeDone { ticket, result });
        if done {
            let me = person("eu", self.channel.as_deref());
            let list = std::iter::once(me).chain(self.others.clone()).collect();
            self.later(ms, Event::Core(CoreEvent::Presence(list)));
        }
    }
}

/// Nenhum caso pode deixar rastro, seja qual for o caminho.
impl Drop for World {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        self.fail = Fail::default();
        self.act(Action::Leave);
        assert!(!self.heard());
        self.run(40_000);
        assert!(self.mic.open.is_none() && self.tests.is_empty());
        assert!(self.mic.choice.is_none(), "o microfone ia abrir de novo");
        assert!(self.out.open.is_none(), "saída aberta");
        assert!(self.captures.is_empty() && self.captures_opening.is_empty());
        assert_eq!(self.key, None, "tecla presa");
        assert!(self.app.call.here_is_empty());
        assert_eq!(self.app.call.channel, None);
    }
}
