//! O mundo cruel do segundo crítico: respostas atrasadas, repetidas, embaralhadas e perdidas,
//! com cliques ao acaso no meio. A cada passo, o que a tela diz tem que bater com o que está
//! ligado lá fora; no fim, nada pode ter ficado ligado.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use jambo_core::{CoreEvent, ProfileView};

use super::world::*;
use crate::{
    settings::{Prefs, VoiceMode},
    storage::Loaded,
    *,
};

struct Rng(u64);

impl Rng {
    fn n(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }

    fn pick<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.n(all.len() as u64) as usize].clone()
    }
}

#[derive(Clone, Copy, Default)]
struct Mode {
    late: bool,
    twice: bool,
    lose: bool,
}

enum Later {
    Event(Box<Event>),
    MicTry(u64),
    MicOpen(u32, Option<String>),
    CaptureOpen(Ticket),
}

struct Cruel {
    app: App,
    seed: u64,
    now: Duration,
    queue: BTreeMap<(Duration, u64), Later>,
    seq: u64,
    rng: Rng,
    mode: Mode,
    transmit: bool,
    stopped: bool,
    silent: bool,
    mic: Device,
    mic_ask: u32,
    out: Device,
    captures: BTreeSet<Ticket>,
    opening: BTreeSet<Ticket>,
    tests: BTreeSet<Ticket>,
    key: Option<String>,
    /// O canal em que o núcleo está.
    node: Option<String>,
    trail: Vec<String>,
}

impl Cruel {
    fn new(seed: u64, mode: Mode) -> Self {
        let now = Duration::from_secs(1000);
        let (app, first) = App::new(Loaded::default(), "1.0.0", now);
        let mut w = Self {
            app,
            seed,
            now,
            queue: BTreeMap::new(),
            seq: 0,
            rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            mode,
            transmit: false,
            stopped: false,
            silent: false,
            mic: Device::new(&["padrão", "headset"]),
            mic_ask: 0,
            out: Device::new(&["alto-falante", "fone"]),
            captures: BTreeSet::new(),
            opening: BTreeSet::new(),
            tests: BTreeSet::new(),
            key: None,
            node: None,
            trail: vec![],
        };
        w.exec(first);
        w.ready();
        w
    }

    fn ready(&mut self) {
        let profile = ProfileView {
            id: "eu".into(),
            name: Some("eu".into()),
            avatar: None,
            banner: None,
            motion: None,
            group_code: Some("codigo-do-grupo".into()),
            groups: Vec::new(),
        };
        self.node = None;
        self.on(Event::NodeReady {
            profile,
            group: group(&["geral", "jogos"]),
            members: vec![person("eu", None)],
            report: report(),
        });
    }

    fn put(&mut self, ms: u64, later: Later) {
        self.seq += 1;
        let at = self.now + Duration::from_millis(ms);
        self.queue.insert((at, self.seq), later);
    }

    fn wait(&mut self) -> u64 {
        if self.mode.late {
            self.rng.pick(&[1, 5, 60, 900, 4000, 12_000, 30_000])
        } else {
            5
        }
    }

    /// Uma resposta a caminho.
    fn reply(&mut self, event: Event) {
        if self.mode.lose && self.rng.n(8) == 0 {
            return;
        }
        let ms = self.wait();
        self.put(ms, Later::Event(Box::new(event.clone())));
        if self.mode.twice && self.rng.n(4) == 0 {
            let ms = ms + self.wait();
            self.put(ms, Later::Event(Box::new(event)));
        }
    }

    /// Um acontecimento que não se perde.
    fn sure(&mut self, event: Event) {
        let ms = self.wait();
        self.put(ms, Later::Event(Box::new(event)));
    }

    fn act(&mut self, action: Action) {
        self.trail.push(format!("{:?} AÇÃO {action:?}", self.now));
        let effects = self.app.act(action, self.now);
        self.exec(effects);
    }

    fn on(&mut self, event: Event) {
        self.trail.push(format!("{:?} chega {event:?}", self.now));
        let effects = self.app.on(event, self.now);
        self.exec(effects);
    }

    fn run(&mut self, ms: u64) {
        let end = self.now + Duration::from_millis(ms);
        loop {
            let event = self.queue.keys().next().copied().filter(|k| k.0 <= end);
            let wake = self.app.next_wake().filter(|at| *at <= end);
            match (event, wake) {
                (Some(key), wake) if wake.is_none_or(|at| key.0 <= at) => {
                    self.now = self.now.max(key.0);
                    self.happen(key);
                }
                (_, Some(at)) => {
                    self.now = self.now.max(at);
                    let effects = self.app.tick(self.now);
                    self.exec(effects);
                }
                _ => break,
            }
        }
        self.now = end;
    }

    fn happen(&mut self, key: (Duration, u64)) {
        match self.queue.remove(&key).unwrap() {
            Later::Event(event) => self.on(*event),
            Later::MicTry(turn) if turn == self.mic.turn => self.try_mic(None),
            Later::MicOpen(ask, device) if ask == self.mic_ask => {
                self.try_mic(Some((device, ask)));
            }
            Later::CaptureOpen(ticket) if self.opening.remove(&ticket) => {
                self.captures.insert(ticket);
                let silence = None;
                self.reply(Event::CaptureOpened { ticket, silence });
            }
            _ => {}
        }
    }

    fn try_mic(&mut self, order: Option<(Option<String>, u32)>) {
        let was_open = self.mic.open.is_some();
        let waits = order.is_none() && self.mic.waits();
        let (event, again) = match order {
            Some((device, ask)) => self.mic.choose(device, ask, None),
            None => self.mic.attempt(None),
        };
        if again {
            self.put(1000, Later::MicTry(self.mic.turn));
        }
        let Some(event) = event else { return };
        match &event {
            DeviceEvent::Opened { .. } if !was_open => self.stopped |= waits,
            DeviceEvent::Missing { .. } => self.stopped = true,
            _ => {}
        }
        self.reply(Event::Mic(event));
    }

    fn heard(&self) -> bool {
        self.transmit && !self.stopped && self.mic.open.is_some()
    }

    fn exec(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            self.trail.push(format!("      -> {effect:?}"));
            self.run_effect(effect);
        }
        self.check();
    }

    fn run_effect(&mut self, effect: Effect) {
        match effect {
            Effect::Node { ticket, cmd } => {
                match &cmd {
                    NodeCmd::Join(channel) => self.node = Some(channel.clone()),
                    NodeCmd::Leave => self.node = None,
                    _ => {}
                }
                let result = Ok(NodeReply::Done);
                self.reply(Event::NodeDone { ticket, result });
            }
            Effect::Silence(on) => self.silent = on,
            Effect::OpenMic { ask, device } => {
                self.mic_ask = ask;
                let ms = self.wait();
                self.put(ms, Later::MicOpen(ask, device));
            }
            Effect::CloseMic { ask } => {
                self.mic_ask = ask;
                self.mic.close(ask);
            }
            Effect::ResumeMic => self.stopped &= self.mic.open.is_none(),
            Effect::Transmit(on) => self.transmit = on,
            Effect::OpenSpeaker { ask, device } => {
                if let (Some(event), _) = self.out.choose(device, ask, None) {
                    self.reply(Event::Speaker(event));
                }
            }
            Effect::CloseSpeaker { ask } => self.out.close(ask),
            Effect::OpenMicTest { ticket, device, .. } => {
                self.tests.insert(ticket);
                let result = Ok(device.unwrap_or("padrão".into()));
                self.reply(Event::MicTestOpened { ticket, result });
            }
            Effect::CloseMicTest(ticket) => {
                self.tests.remove(&ticket);
            }
            Effect::Play { ticket, .. } => {
                let result = Ok(());
                self.reply(Event::SoundDone { ticket, result });
            }
            Effect::OpenCam { ticket, .. } | Effect::OpenScreen { ticket, .. } => {
                self.opening.insert(ticket);
                let ms = self.wait();
                self.put(ms, Later::CaptureOpen(ticket));
            }
            Effect::CloseCapture(ticket) => {
                self.captures.remove(&ticket);
                self.opening.remove(&ticket);
            }
            Effect::ListScreens => {
                let source = Source {
                    id: 1,
                    name: "t".into(),
                    is_window: false,
                };
                self.reply(Event::Screens(Ok(vec![source])));
            }
            Effect::HoldKey { ticket, key } => {
                self.key = Some(key);
                let result = Ok(());
                self.reply(Event::KeyHeld { ticket, result });
            }
            Effect::ReleaseKey(ticket) => {
                self.key = None;
                let result = Ok(());
                self.reply(Event::KeyReleased { ticket, result });
            }
            Effect::StartNode => self.sure(Event::NodeReady {
                profile: self.app.profile.clone(),
                group: group(&["geral", "jogos"]),
                members: vec![person("eu", None)],
                report: report(),
            }),
            _ => {}
        }
    }

    fn sure_that(&self, ok: bool, what: &str) {
        if !ok {
            let from = self.trail.len().saturating_sub(40);
            panic!(
                "semente {}: {what}\n{}",
                self.seed,
                self.trail[from..].join("\n")
            );
        }
    }

    fn coming(&self, is: impl Fn(&Event) -> bool) -> bool {
        let mut later = self.queue.values();
        later.any(|later| matches!(later, Later::Event(event) if is(event)))
    }

    fn check(&self) {
        let call = &self.app.call;
        let heard = self.heard();
        self.sure_that(!heard || !call.muted(), "no ar com o mudo ligado");
        self.sure_that(!heard || call.channel.is_some(), "no ar fora do canal");
        self.sure_that(!heard || self.app.transmitting(), "no ar sem a tela dizer");
        self.sure_that(self.silent == call.deafened, "ensurdecido e ouvindo");
        for ticket in &self.captures {
            let is = |c: &call::Capture| {
                c.live == Some(*ticket) || c.pending.as_ref().is_some_and(|p| p.ticket == *ticket)
            };
            let known = is(&call.cam) || is(&call.screen);
            self.sure_that(known, "captura ligada sem a tela dizer");
        }
        for live in [call.cam.live, call.screen.live].into_iter().flatten() {
            let lost =
                |e: &Event| matches!(e, Event::CaptureLost { ticket, .. } if *ticket == live);
            let ok = self.captures.contains(&live) || self.coming(lost);
            self.sure_that(ok, "a tela diz que a captura está ligada, e ela fechou");
        }
        if self.mode.lose {
            return; // Sem o aviso, não dá pra saber o que vem agora.
        }
        if self.app.transmitting() && !heard {
            let gone = |e: &Event| {
                matches!(
                    e,
                    Event::Mic(DeviceEvent::Lost { .. } | DeviceEvent::Missing { .. })
                )
            };
            self.sure_that(self.coming(gone), "diz que fala, e ninguém ouve");
        }
        let quiet = !self.coming(|e| matches!(e, Event::NodeDone { .. }));
        let settled = quiet && call.joining.is_none() && self.app.phase == Phase::Ready;
        let same = call.channel == self.node;
        self.sure_that(!settled || same, "canal mostrado diferente do núcleo");
    }

    fn step(&mut self) {
        let ids = [None, Some("headset".to_owned())];
        match self.rng.n(30) {
            0 | 1 => self.act(Action::Join("geral".into())),
            2 => self.act(Action::Join("jogos".into())),
            3 => self.act(Action::Leave),
            4 | 5 => self.act(Action::ToggleMute),
            6 | 7 => self.act(Action::ToggleDeafen),
            8 | 9 => self.act(Action::ToggleCam),
            10 => self.act(Action::ToggleScreen),
            11 | 12 => {
                let (source, sound) = (1, true);
                self.act(Action::ShareScreen { source, sound });
            }
            13 | 14 => {
                let next = Prefs {
                    mic_id: self.rng.pick(&ids),
                    cam_id: self.rng.pick(&ids),
                    voice_mode: self.rng.pick(&[VoiceMode::Aberto, VoiceMode::Apertar]),
                    ..self.app.prefs().clone()
                };
                self.act(Action::Apply(Box::new(next)));
            }
            15 => {
                if let Some(name) = self.mic.open.take() {
                    self.stopped = true;
                    self.mic.turn += 1;
                    self.put(20, Later::MicTry(self.mic.turn));
                    let (ask, error) = (self.mic.ask, DeviceError::Gone);
                    self.reply(Event::Mic(DeviceEvent::Lost { ask, name, error }));
                }
            }
            16 => {
                if let Some(ticket) = self.captures.pop_first() {
                    let error = CaptureError::CameraGone;
                    self.sure(Event::CaptureLost { ticket, error });
                }
            }
            17..=19 => {
                let channel = self.node.clone();
                let mut list = vec![person("eu", channel.as_deref())];
                for id in ["ana", "bia"] {
                    if self.rng.n(3) > 0 {
                        list.push(person(id, channel.as_deref()));
                    }
                }
                self.reply(Event::Core(CoreEvent::Presence(list)));
            }
            20..=22 => {
                let id: String = self.rng.pick(&["ana", "bia"]).into();
                let state = self.rng.pick(&[
                    LinkState::Direct,
                    LinkState::Relayed,
                    LinkState::Reconnecting,
                    LinkState::Failed(LinkFailure::Silent),
                ]);
                self.reply(Event::Link {
                    id: id.clone(),
                    state,
                    attempts: 1,
                });
                let state = PeerState {
                    wants_cam: true,
                    wants_screen: true,
                    ..PeerState::default()
                };
                self.reply(Event::Peer { id, state });
            }
            23 | 24 => {
                let down = self.rng.n(2) == 0;
                self.on(Event::Key { down });
            }
            25 => {
                let id = self.rng.pick(&["ana", "bia"]).into();
                self.reply(Event::LinkGone(id));
            }
            26 => {
                if let Some(ticket) = self.captures.first().copied() {
                    let why = Pause::Minimized;
                    self.reply(Event::CapturePaused { ticket, why });
                    self.reply(Event::CaptureResumed(ticket));
                }
            }
            27 if self.rng.n(4) == 0 => {
                self.node = None;
                self.on(Event::NodeFailed("a rede parou".into()));
                self.act(Action::Restart);
            }
            _ => self.act(Action::CloseSettings),
        }
    }
}

fn storms(mode: Mode) {
    for seed in 1..=400 {
        let mut w = Cruel::new(seed, mode);
        for _ in 0..90 {
            let ms = w.rng.pick(&[0, 1, 40, 700, 3000, 9000]);
            w.run(ms);
            w.step();
        }
        w.act(Action::Leave);
        w.run(200_000);
        let mic = w.mic.open.is_none() && w.mic.choice.is_none();
        w.sure_that(mic, "microfone aberto no fim");
        w.sure_that(w.captures.is_empty(), "captura aberta no fim");
        w.sure_that(w.out.open.is_none(), "saída aberta no fim");
        w.sure_that(w.tests.is_empty(), "teste de microfone aberto no fim");
        w.sure_that(w.key.is_none(), "tecla presa no fim");
        w.sure_that(w.node.is_none(), "o núcleo ficou no canal");
        w.sure_that(!w.app.panel.applying, "Ajustes presos em Aplicando");
        w.sure_that(!w.app.form.busy, "formulário preso");
    }
}

#[test]
fn respostas_em_ordem() {
    storms(Mode::default());
}

#[test]
fn respostas_atrasadas_e_embaralhadas() {
    let late = true;
    storms(Mode {
        late,
        ..Mode::default()
    });
}

#[test]
fn respostas_atrasadas_e_repetidas() {
    let (late, twice, lose) = (true, true, false);
    storms(Mode { late, twice, lose });
}

#[test]
fn respostas_atrasadas_repetidas_e_perdidas() {
    let (late, twice, lose) = (true, true, true);
    storms(Mode { late, twice, lose });
}
