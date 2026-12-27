//! Um `App` de mentira, montado só pelas portas públicas dele: sem rede, sem som e sem
//! câmera. Tudo o que ele pede ao programa dá certo na hora.

use std::{collections::VecDeque, sync::Arc, time::Duration};

use jambo_app::{
    links::{LinkNumbers, LinkPath, VideoNumbers},
    settings::{Device, Devices, Prefs},
    storage::Loaded,
    *,
};
use jambo_core::{
    sounds::{SoundPick, Which},
    Blob, ChannelView, CheckState, CoreEvent, GroupView, MemberView, NetReport, NetStatus,
    ProfileView,
};
use jambo_ui::{Answer, Ask, Message, Moving, Nv12, Output, Photo, Plane, Ui, Usage};

pub struct World {
    pub app: App,
    pub ui: Ui,
    now: Duration,
    members: Vec<MemberView>,
    channel: Option<String>,
    /// A última captura aberta.
    pub capture: Option<Ticket>,
    /// Os pedidos que ficam sem resposta, pra mostrar o meio do caminho.
    pub hold: fn(&Effect) -> bool,
    /// O que a tela pediu ao iced, pra janela de verdade.
    pub tasks: Vec<iced::Task<Message>>,
    /// Quantas vezes a altura das vozes já mudou.
    turn: usize,
}

pub fn person(id: &str, name: &str, channel: Option<&str>) -> MemberView {
    MemberView {
        id: id.into(),
        name: name.into(),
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

pub fn report(status: NetStatus) -> NetReport {
    NetReport {
        status,
        relay: CheckState::Ok,
        relay_url: None,
        dht: CheckState::Ok,
        dht_nodes: 10,
        clock: CheckState::Ok,
        clock_offset_secs: Some(0),
        neighbors: 3,
        reconnects: 0,
        retry_in_secs: None,
        last_error: None,
        surroundings: None,
    }
}

pub fn profile(name: Option<&str>, code: Option<&str>) -> ProfileView {
    ProfileView {
        id: "eu".into(),
        name: name.map(Into::into),
        avatar: None,
        banner: None,
        motion: None,
        group_code: code.map(Into::into),
        groups: Vec::new(),
    }
}

pub fn group(channels: &[(&str, &str)]) -> GroupView {
    let channel = |(id, name): &(&str, &str)| ChannelView {
        id: (*id).into(),
        name: (*name).into(),
    };
    GroupView {
        name: "Jambolândia".into(),
        channels: channels.iter().map(channel).collect(),
    }
}

impl World {
    /// O app abrindo, antes de o núcleo responder.
    pub fn closed(prefs: Prefs) -> Self {
        let now = Duration::from_secs(1000);
        let mut loaded = Loaded::default();
        loaded.saved.prefs = prefs;
        let (app, first) = App::new(loaded, "0.2.0", now);
        let mut world = Self {
            app,
            ui: Ui::new(),
            now,
            members: Vec::new(),
            channel: None,
            capture: None,
            hold: |_| false,
            tasks: Vec::new(),
            turn: 0,
        };
        world.exec(first);
        world.sync();
        world
    }

    pub fn ready(
        prefs: Prefs,
        profile: ProfileView,
        group: GroupView,
        members: Vec<MemberView>,
    ) -> Self {
        let mut world = Self::closed(prefs);
        world.members.clone_from(&members);
        let report = report(NetStatus::Connected);
        world.on(Event::NodeReady {
            profile,
            group,
            members,
            report,
        });
        world.run(3000);
        world
    }

    pub fn act(&mut self, action: Action) {
        let effects = self.app.act(action, self.now);
        self.exec(effects);
        self.sync();
    }

    pub fn on(&mut self, event: Event) {
        let effects = self.app.on(event, self.now);
        self.exec(effects);
        self.sync();
    }

    /// Passa o tempo.
    pub fn run(&mut self, ms: u64) {
        let end = self.now + Duration::from_millis(ms);
        while let Some(at) = self.app.next_wake().filter(|at| *at <= end) {
            self.now = at.max(self.now);
            let effects = self.app.tick(self.now);
            self.exec(effects);
        }
        self.now = end;
        self.sync();
    }

    /// Uma mensagem da tela, como o programa final faria.
    pub fn send(&mut self, message: impl Into<Message>) {
        let output = self.ui.update(message.into(), &self.app);
        self.output(output);
        self.sync();
    }

    fn sync(&mut self) {
        // Cada resposta pode mudar o `App` de novo.
        for _ in 0..8 {
            let output = self.ui.sync(&self.app);
            if output.actions.is_empty() && output.asks.is_empty() {
                return self.output(output);
            }
            self.output(output);
        }
        panic!("a tela e o App não se acertam");
    }

    fn output(&mut self, output: Output) {
        self.tasks.extend(output.task);
        for action in output.actions {
            let effects = self.app.act(action, self.now);
            self.exec(effects);
        }
        for ask in output.asks {
            let answer = match ask {
                Ask::PickPhoto => {
                    let motion = Some(Blob::from(vec![3]));
                    Answer::Picked(Ok(Some(("foto:nova".into(), photo(3), motion))))
                }
                Ask::OpenMotion(motion) => {
                    let moving = moving(motion.first().copied().unwrap_or_default());
                    Answer::Moving(motion, moving)
                }
                Ask::PickSound(whose, which) => {
                    Answer::PickedSound(whose, which, Ok(Some(Blob::from(vec![1]))))
                }
                Ask::OpenPhoto(url) => {
                    let seed = url.strip_prefix("foto:").and_then(|n| n.parse().ok());
                    Answer::Opened(url, seed.map(photo))
                }
                Ask::PickBanner => {
                    Answer::PickedBanner(Ok(Some(("banner:nova".into(), banner(3)))))
                }
                Ask::OpenBanner(url) => {
                    let seed = url.strip_prefix("banner:").and_then(|n| n.parse().ok());
                    Answer::Opened(url, seed.map(banner))
                }
                Ask::Copy(_) => Answer::Copied(true),
                Ask::Random => Answer::Random(Some([7; 16])),
                Ask::Usage(false) => continue,
                Ask::Usage(true) => Answer::Usage(Usage {
                    cpu: Some(1.4),
                    memory_mb: 96,
                }),
                Ask::Report(problem) => {
                    let effects = self.app.on(Event::Problem(problem), self.now);
                    self.exec(effects);
                    continue;
                }
            };
            let output = self.ui.update(answer.into(), &self.app);
            self.output(output);
        }
    }

    fn numbers() -> LinkNumbers {
        let video = |screen, kbps, fps, size| VideoNumbers {
            screen,
            kbps: Some(kbps),
            fps: Some(fps),
            size: Some(size),
            frozen_secs: 0.0,
            limited: None,
        };
        LinkNumbers {
            path: Some(LinkPath::Direct),
            down_kbps: Some(4210),
            up_kbps: Some(1530),
            jitter_ms: Some(4),
            wait_ms: Some(40),
            voice_db: Some(-22),
            screen_db: Some(-31),
            incoming: vec![video(true, 3900, 30.0, (1920, 1080))],
            outgoing: vec![video(false, 1450, 30.0, (1280, 720))],
        }
    }

    /// Muda a lista de pessoas.
    pub fn people(&mut self, change: impl FnOnce(&mut Vec<MemberView>)) {
        change(&mut self.members);
        self.announce();
    }

    fn announce(&mut self) {
        for m in self.members.iter_mut().filter(|m| m.is_me) {
            m.channel.clone_from(&self.channel);
        }
        let list = self.members.clone();
        let effects = self
            .app
            .on(Event::Core(CoreEvent::Presence(list)), self.now);
        self.exec(effects);
    }

    /// Entra no canal, com todo mundo dele ligado.
    pub fn enter(&mut self, channel: &str) {
        self.act(Action::Join(channel.into()));
        self.run(3000);
        let there = |m: &&MemberView| !m.is_me && m.channel.as_deref() == Some(channel);
        let ids: Vec<_> = self
            .members
            .iter()
            .filter(there)
            .map(|m| m.id.clone())
            .collect();
        for id in ids {
            self.link(&id, LinkState::Direct, 0);
            self.measure(&id, 24.0);
        }
        self.run(1000);
    }

    /// A imagem de alguém chega.
    pub fn video(&mut self, id: &str, kind: Video, size: (u32, u32)) {
        self.on(Event::Video {
            id: id.into(),
            kind,
            on: true,
        });
        let slot = self.ui.slot(id, kind);
        assert!(slot.show(Arc::new(Fake::new(size))), "imagem de mentira");
    }

    fn exec(&mut self, effects: Vec<Effect>) {
        let mut queue: VecDeque<_> = effects.into();
        while let Some(effect) = queue.pop_front() {
            if self.ui.effect(&effect) || (self.hold)(&effect) {
                continue;
            }
            for event in self.reply(effect) {
                queue.extend(self.app.on(event, self.now));
            }
        }
    }

    // ——— Daqui pra baixo, o que muda quando o `jambo-app` muda. ———

    pub fn link(&mut self, id: &str, state: LinkState, attempts: u32) {
        self.on(Event::Link {
            id: id.into(),
            state,
            attempts,
        });
    }

    /// A ligação com essa pessoa não dá certo.
    pub fn link_fails(&mut self, id: &str) {
        self.link_state(id, LinkState::Failed(LinkFailure::Unreachable));
    }

    pub fn link_state(&mut self, id: &str, state: LinkState) {
        self.link(id, state, 2);
    }

    pub fn measure(&mut self, id: &str, rtt: f32) {
        let measure = Measure {
            up_bps: Some(20_000_000),
            up_floor: false,
            rtt_ms: Some(rtt),
            queue_ms: Some(0.0),
            loss: Some(0.0),
            loss_in: Some(0.0),
            silent_secs: Some(0),
        };
        self.on(Event::Measure {
            id: id.into(),
            measure,
            numbers: Self::numbers(),
        });
    }

    /// A altura das vozes de todos, diferente a cada vez.
    #[allow(dead_code)] // Só a janela usa.
    pub fn voices(&mut self) {
        self.turn += 1;
        let level = |i: usize| -60.0 + ((self.turn + i * 7) % 40) as f32;
        let all = self.members.iter().enumerate();
        let levels = all.map(|(i, m)| (m.id.clone(), level(i))).collect();
        self.on(Event::Levels(levels));
    }

    pub fn screen_sound(&mut self, id: &str) {
        self.on(Event::Sending {
            id: id.into(),
            sending: Sending {
                cam: false,
                screen: true,
                screen_sound: true,
            },
        });
    }

    fn reply(&mut self, effect: Effect) -> Vec<Event> {
        let opened = |ask, device: Option<String>, name: &str| DeviceEvent::Opened {
            ask,
            name: device.unwrap_or(name.into()),
            by: OpenedBy::Asked,
        };
        let event = match effect {
            Effect::Node { ticket, cmd } => {
                let reply = match cmd {
                    NodeCmd::CreateChannel(name) => NodeReply::Channel(name),
                    NodeCmd::SaveProfile {
                        name,
                        avatar,
                        banner,
                        motion,
                    } => {
                        let mut new = self.app.profile.clone();
                        (new.name, new.avatar, new.banner) = (Some(name), avatar, banner);
                        new.motion = motion;
                        NodeReply::Profile(new)
                    }
                    NodeCmd::SetCode(code) => {
                        let mut new = self.app.profile.clone();
                        new.group_code = Some(code);
                        NodeReply::Profile(new)
                    }
                    NodeCmd::ForgetGroup(code) => {
                        let mut new = self.app.profile.clone();
                        new.groups.retain(|g| g.code != code);
                        NodeReply::Profile(new)
                    }
                    NodeCmd::SetSound { which, data } => {
                        let mut sounds = self.app.sounds.clone();
                        let pick = data.map(|data| SoundPick {
                            by: self.app.profile.id.clone(),
                            data: Some(data),
                        });
                        match which {
                            Which::Enter => sounds.enter = pick,
                            Which::Leave => sounds.leave = pick,
                        }
                        self.on(Event::Core(CoreEvent::Sounds(sounds)));
                        NodeReply::Done
                    }
                    NodeCmd::Join(id) => {
                        self.channel = Some(id);
                        self.announce();
                        NodeReply::Done
                    }
                    NodeCmd::Leave => {
                        self.channel = None;
                        self.announce();
                        NodeReply::Done
                    }
                    _ => NodeReply::Done,
                };
                Event::NodeDone {
                    ticket,
                    result: Ok(reply),
                }
            }
            Effect::OpenMic { ask, device } => {
                Event::Mic(opened(ask, device, "Microfone (HyperX)"))
            }
            Effect::OpenSpeaker { ask, device } => {
                Event::Speaker(opened(ask, device, "Fones (HyperX)"))
            }
            Effect::OpenMicTest { ticket, .. } => Event::MicTestOpened {
                ticket,
                result: Ok("Microfone (HyperX QuadCast)".into()),
            },
            Effect::Play {
                ticket,
                sound:
                    Sound::Entered
                    | Sound::Left
                    | Sound::On
                    | Sound::Off
                    | Sound::Watch
                    | Sound::Hear(..),
                ..
            } => Event::SoundDone {
                ticket,
                result: Ok(()),
            },
            Effect::OpenCam { ticket, .. } | Effect::OpenScreen { ticket, .. } => {
                self.capture = Some(ticket);
                Event::CaptureOpened {
                    ticket,
                    silence: None,
                }
            }
            Effect::ListScreens => Event::Screens(Ok(sources())),
            Effect::HoldKey { ticket, .. } => Event::KeyHeld {
                ticket,
                result: Ok(()),
            },
            Effect::ReleaseKey(ticket) => Event::KeyReleased {
                ticket,
                result: Ok(()),
            },
            Effect::SaveSettings(_) => Event::SettingsSaved(Ok(())),
            Effect::ListDevices => Event::Devices(devices().into()),
            Effect::CheckUpdate => Event::UpdateFound(Ok(None)),
            Effect::Export(_) => Event::Exported(Ok("jambo-diagnostico.zip".into())),
            _ => return Vec::new(),
        };
        vec![event]
    }
}

fn sources() -> Vec<Source> {
    let all = [
        ("Tela 1 (principal)", false),
        ("Tela 2", false),
        ("Minecraft 1.21.4 - Multijogador (servidor da galera)", true),
        ("trabalho-final-versao-3.docx - Word", true),
        ("Calculadora", true),
        ("🎮 Steam", true),
    ];
    let source = |(i, (name, is_window)): (usize, &(&str, bool))| Source {
        id: i as u64 + 1,
        name: (*name).into(),
        is_window: *is_window,
    };
    all.iter().enumerate().map(source).collect()
}

fn devices() -> Devices {
    let device = |id: &str, name: &str| Device {
        id: id.into(),
        name: name.into(),
    };
    Devices {
        mics: vec![
            device("m1", "Microfone (HyperX QuadCast)"),
            device("m2", "Grupo de microfones (Realtek(R) Audio)"),
        ],
        cams: vec![device("c1", "Logitech C920")],
        speakers: vec![
            device("s1", "Fones de ouvido (HyperX Cloud II)"),
            device("s2", "Alto-falantes (Realtek(R) Audio)"),
        ],
    }
}

/// Uma foto de mentira: um degradê com um círculo.
fn photo(seed: u32) -> Photo {
    let side = 128;
    let point = |i: u32| {
        let (x, y) = (i % side, i / side);
        let (dx, dy) = (x.abs_diff(64), y.abs_diff(56));
        let inside = dx * dx + dy * dy < 900;
        let base = [seed * 60 % 256, x * 2, 255 - y * 2];
        let color = if inside { [250, 226, 190] } else { base };
        [color[0] as u8, color[1] as u8, color[2] as u8, 255]
    };
    let rgba = (0..side * side).flat_map(point).collect();
    Photo::new(side, side, rgba).expect("medida certa")
}

/// Uma foto que se mexe de mentira: três cores, uma por vez.
fn moving(seed: u8) -> Option<Moving> {
    let frames = (0..3).map(|n| (Duration::from_millis(100), photo(u32::from(seed) + n)));
    Moving::new(frames.collect())
}

/// Um banner de mentira: um pôr do sol, com uma moldura branca pra ver se nada foi cortado.
fn banner(seed: u32) -> Photo {
    let (width, height) = (720, 240);
    let point = |i: u32| {
        let (x, y) = (i % width, i / width);
        let (dx, dy) = (x.abs_diff(500), y.abs_diff(150));
        let color = if x < 3 || y < 3 || x >= width - 3 || y >= height - 3 {
            [255, 255, 255]
        } else if y > 170 {
            [30, 20 + seed * 10, 60 + (x + y) % 20]
        } else if dx * dx + dy * dy < 3600 {
            [255, 220, 130]
        } else {
            [120 + y / 2, 40 + y / 2, 110 - y / 4 + seed * 5]
        };
        [color[0] as u8, color[1] as u8, color[2] as u8, 255]
    };
    let rgba = (0..width * height).flat_map(point).collect();
    Photo::new(width, height, rgba).expect("medida certa")
}

/// Uma imagem NV12 de mentira: barras de cor, um degradê de cinza e uma moldura branca de
/// um ponto, pra ver se nada foi cortado.
pub struct Fake {
    size: (u32, u32),
    luma: Vec<u8>,
    chroma: Vec<u8>,
}

/// As barras em BT.709 de faixa limitada: branco, amarelo, ciano, verde, magenta, vermelho,
/// azul e preto, com 75% de brilho.
const BARS: [(u8, u8, u8); 8] = [
    (180, 128, 128),
    (168, 44, 136),
    (145, 147, 44),
    (133, 63, 52),
    (63, 193, 204),
    (51, 109, 212),
    (28, 212, 120),
    (16, 128, 128),
];

impl Fake {
    pub fn new((w, h): (u32, u32)) -> Self {
        let bar = |x: u32| BARS[(x * 8 / w).min(7) as usize];
        let low = h * 3 / 4;
        let luma = |i: u32| {
            let (x, y) = (i % w, i / w);
            if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                235
            } else if y >= low {
                16 + (x * 219 / w) as u8
            } else {
                bar(x).0
            }
        };
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let chroma = |i: u32| {
            let (x, y) = (i % cw * 2, i / cw * 2);
            let (_, u, v) = if y >= low { (0, 128, 128) } else { bar(x) };
            [u, v]
        };
        Self {
            size: (w, h),
            luma: (0..w * h).map(luma).collect(),
            chroma: (0..cw * ch).flat_map(chroma).collect(),
        }
    }
}

impl Nv12 for Fake {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn luma(&self) -> Plane<'_> {
        Plane {
            data: &self.luma,
            stride: self.size.0 as usize,
        }
    }

    fn chroma(&self) -> Plane<'_> {
        Plane {
            data: &self.chroma,
            stride: self.size.0.div_ceil(2) as usize * 2,
        }
    }
}
