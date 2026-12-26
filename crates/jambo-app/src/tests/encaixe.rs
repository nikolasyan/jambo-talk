//! As regras ligadas no `jambo-media` de verdade, com aparelhos de mentira: nada toca e nada
//! é ouvido. É aqui que se vê se os dois entendem o mesmo pelos mesmos pedidos.

use std::{
    collections::BTreeMap,
    sync::{
        mpsc::{channel, Receiver},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use jambo_core::ProfileView;
use jambo_media::{
    call::{self, Parts, Why},
    clock::Clock,
    codec::Packet,
    device::{self, Choice, DeviceId, Devices, Direction, Feed, Fill, ScreenFeed, Stream},
    fake::{FakeCodec, FakeDevices},
    loopback::Source,
    mic::{EchoMode, NoiseMode, Steps},
};

use super::world::{group, person, report};
use crate::{
    settings::{Echo, Prefs, VoiceMode},
    storage::Loaded,
    Action, App, DeviceError, DeviceEvent, Effect, Event, Field, NodeReply, OpenedBy,
};

struct Watch(Instant);

impl Clock for Watch {
    fn now(&self) -> u64 {
        50_000_000 + self.0.elapsed().as_micros() as u64
    }
}

/// Aparelhos de mentira em que alguns demoram pra abrir, em ms.
struct Slow {
    fake: FakeDevices,
    delays: Mutex<BTreeMap<String, u64>>,
}

impl Devices for Slow {
    fn list(&self, direction: Direction) -> Result<Vec<device::Device>, device::DeviceError> {
        self.fake.list(direction)
    }

    fn default_id(&self, direction: Direction) -> Result<Option<DeviceId>, device::DeviceError> {
        self.fake.default_id(direction)
    }

    fn open_input(
        &self,
        id: &DeviceId,
        feed: Feed,
    ) -> Result<Box<dyn Stream>, device::DeviceError> {
        let ms = self.delays.lock().unwrap().get(&id.0).copied();
        std::thread::sleep(Duration::from_millis(ms.unwrap_or(0)));
        self.fake.open_input(id, feed)
    }

    fn open_output(
        &self,
        id: &DeviceId,
        fill: Fill,
    ) -> Result<Box<dyn Stream>, device::DeviceError> {
        self.fake.open_output(id, fill)
    }

    fn open_loopback(
        &self,
        id: &DeviceId,
        feed: Feed,
    ) -> Result<Box<dyn Stream>, device::DeviceError> {
        self.fake.open_loopback(id, feed)
    }

    fn open_screen(&self, source: Source, feed: ScreenFeed) -> Result<Box<dyn Stream>, String> {
        self.fake.open_screen(source, feed)
    }
}

struct Rig {
    app: App,
    media: call::Sound,
    fake: FakeDevices,
    slow: Arc<Slow>,
    events: Receiver<call::Event>,
    /// Um por pacote de voz que foi pra rede.
    sent: Receiver<()>,
    start: Instant,
    /// A hora da próxima fala, em microssegundos.
    spoken: u64,
}

fn error(error: device::DeviceError) -> DeviceError {
    match error {
        device::DeviceError::NoDevice => DeviceError::NoDevice,
        device::DeviceError::Gone => DeviceError::Gone,
        device::DeviceError::Busy => DeviceError::Busy,
        device::DeviceError::Blocked => DeviceError::Blocked,
        device::DeviceError::ServiceStopped => DeviceError::ServiceStopped,
        device::DeviceError::NoAnswer => DeviceError::NoAnswer,
        device::DeviceError::Other(why) => DeviceError::Other(why),
    }
}

fn by(why: Why) -> OpenedBy {
    match why {
        Why::Asked => OpenedBy::Asked,
        Why::Fallback => OpenedBy::Fallback,
        Why::Back => OpenedBy::Back,
        Why::DefaultMoved => OpenedBy::DefaultMoved,
        Why::Recovered => OpenedBy::Recovered,
    }
}

fn translated(event: call::Event) -> Option<(Direction, DeviceEvent)> {
    Some(match event {
        call::Event::Opened {
            direction,
            ask,
            device,
            why,
        } => {
            let (name, by) = (device.id.0, by(why));
            (direction, DeviceEvent::Opened { ask, name, by })
        }
        call::Event::Refused {
            direction,
            ask,
            why,
            error: why_not,
        } => {
            let (by, error) = (by(why), error(why_not));
            (direction, DeviceEvent::Refused { ask, by, error })
        }
        call::Event::Lost {
            direction,
            ask,
            device,
            error: why,
        } => {
            let (name, error) = (device.id.0, error(why));
            (direction, DeviceEvent::Lost { ask, name, error })
        }
        call::Event::Missing {
            direction,
            ask,
            error: why,
        } => {
            let error = error(why);
            (direction, DeviceEvent::Missing { ask, error })
        }
        call::Event::Blind { direction, .. } => (direction, DeviceEvent::Blind),
        _ => return None,
    })
}

fn choice(id: Option<String>) -> Choice {
    id.map_or(Choice::Default, |id| Choice::Only(DeviceId(id)))
}

impl Rig {
    fn new(mics: &[&str], mic_id: Option<&str>) -> Self {
        let fake = FakeDevices::default();
        for id in mics {
            fake.plug(Direction::Input, id);
        }
        fake.plug(Direction::Output, "fone de ouvido");
        fake.set_headphones("fone de ouvido");
        let slow = Arc::new(Slow {
            fake: fake.clone(),
            delays: Mutex::default(),
        });
        let (say, events) = channel();
        let say = Mutex::new(say);
        let (wire, sent) = channel();
        let start = Instant::now();
        let parts = Parts {
            devices: slow.clone(),
            codec: Arc::new(FakeCodec),
            clock: Arc::new(Watch(start)),
            steps: Steps::default(),
        };
        let media = call::Sound::start(
            parts,
            move |_: Packet| {
                let _ = wire.send(());
            },
            move |event| {
                let _ = say.lock().unwrap().send(event);
            },
        );
        let mut loaded = Loaded::default();
        loaded.saved.prefs = Prefs {
            mic_id: mic_id.map(Into::into),
            channel_sounds: false,
            ..Prefs::default()
        };
        let (app, _) = App::new(loaded, "1.0.0", Duration::ZERO);
        let mut rig = Self {
            app,
            media: media.unwrap(),
            fake,
            slow,
            events,
            sent,
            start,
            spoken: 0,
        };
        rig.on(Event::NodeReady {
            profile: ProfileView {
                id: "eu".into(),
                name: Some("eu".into()),
                avatar: None,
                banner: None,
                motion: None,
                group_code: Some("codigo-do-grupo".into()),
                groups: Vec::new(),
            },
            group: group(&["geral"]),
            members: vec![person("eu", None)],
            report: report(),
        });
        rig
    }

    fn act(&mut self, action: Action) {
        let effects = self.app.act(action, self.start.elapsed());
        self.exec(effects);
    }

    fn on(&mut self, event: Event) {
        let effects = self.app.on(event, self.start.elapsed());
        self.exec(effects);
    }

    fn join(&mut self) {
        self.act(Action::Join("geral".into()));
    }

    fn apply(&mut self, change: impl FnOnce(&mut Prefs)) {
        let mut next = self.app.prefs().clone();
        change(&mut next);
        self.act(Action::Apply(Box::new(next)));
    }

    fn exec(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            let mic = self.media.mic().clone();
            match effect {
                Effect::OpenMic { ask, device } => self.media.set_input(Some(choice(device)), ask),
                Effect::CloseMic { ask } => self.media.set_input(None, ask),
                Effect::OpenSpeaker { ask, device } => {
                    self.media.set_output(Some(choice(device)), ask);
                }
                Effect::CloseSpeaker { ask } => self.media.set_output(None, ask),
                Effect::Transmit(on) => mic.set_muted(!on),
                Effect::ResumeMic => mic.resume(),
                Effect::TuneMic(tune) => {
                    mic.set_volume(tune.volume);
                    mic.set_gate(tune.gate);
                    mic.set_noise(match tune.noise {
                        None => NoiseMode::Off,
                        Some(_) => NoiseMode::Standard,
                    });
                    mic.set_echo(match tune.echo {
                        Echo::Automatico => EchoMode::Auto,
                        Echo::Sempre => EchoMode::Always,
                        Echo::Nunca => EchoMode::Never,
                    });
                }
                Effect::Node { ticket, .. } => {
                    let result = Ok(NodeReply::Done);
                    self.on(Event::NodeDone { ticket, result });
                }
                Effect::HoldKey { ticket, .. } => {
                    let result = Ok(());
                    self.on(Event::KeyHeld { ticket, result });
                }
                _ => {}
            }
        }
    }

    fn run(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            while let Ok(event) = self.events.try_recv() {
                match translated(event) {
                    Some((Direction::Input, event)) => self.on(Event::Mic(event)),
                    Some((Direction::Output, event)) => self.on(Event::Speaker(event)),
                    None => {}
                }
            }
            let effects = self.app.tick(self.start.elapsed());
            self.exec(effects);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Espera até acontecer, com um teto folgado: a máquina pode estar ocupada.
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..1000 {
            if done(self) {
                return;
            }
            self.run(10);
        }
        panic!("não aconteceu: {what}");
    }

    /// Alguém fala nesse microfone. Devolve quantos pacotes de voz foram pra rede.
    fn speak(&mut self, id: &str) -> usize {
        while self.sent.try_recv().is_ok() {}
        for _ in 0..20 {
            let tone: Vec<f32> = (0..480).map(|i| 0.4 * (i as f32 * 0.0576).sin()).collect();
            self.fake.speak(id, &tone, 60_000_000 + self.spoken);
            self.spoken += 10_000;
            std::thread::sleep(Duration::from_millis(3));
        }
        std::thread::sleep(Duration::from_millis(100));
        self.sent.try_iter().count()
    }

    fn is_open(&self, id: &str) -> bool {
        self.fake.open().iter().any(|open| open == id)
    }
}

#[test]
fn entrar_no_mudo_nao_manda_voz_e_desligar_o_mudo_manda() {
    let mut rig = Rig::new(&["notebook"], None);
    rig.act(Action::ToggleMute);
    rig.join();
    rig.until("abrir", |r| r.app.call.mic.on);
    assert_eq!(rig.speak("notebook"), 0);
    rig.act(Action::ToggleMute);
    assert!(rig.speak("notebook") > 0);
    rig.act(Action::Leave);
    rig.until("fechar", |r| r.fake.open().is_empty());
}

#[test]
fn apertar_pra_falar_so_manda_com_a_tecla() {
    let mut rig = Rig::new(&["notebook"], None);
    rig.apply(|p| p.voice_mode = VoiceMode::Apertar);
    rig.join();
    rig.until("abrir", |r| r.app.call.mic.on);
    assert_eq!(rig.speak("notebook"), 0);
    rig.on(Event::Key { down: true });
    assert!(rig.speak("notebook") > 0);
    rig.on(Event::Key { down: false });
    rig.speak("notebook"); // O fim da fala ainda sai.
    assert_eq!(rig.speak("notebook"), 0);
}

#[test]
fn recusa_velha_nao_responde_a_entrada_nova_nem_deixa_o_microfone_aberto() {
    let mut rig = Rig::new(&["notebook", "fone"], None);
    rig.join();
    rig.until("ir ao ar", |r| r.app.transmitting());
    // O padrão do Windows vira um fone que demora e não abre.
    let slow = ("fone".to_owned(), 2500);
    rig.slow.delays.lock().unwrap().extend([slow]);
    rig.fake.refuse("fone", Some(device::DeviceError::NoAnswer));
    rig.fake.set_default(Direction::Input, "fone");
    rig.run(2300);
    rig.act(Action::Leave);
    rig.run(100);
    rig.fake.set_default(Direction::Input, "notebook");
    rig.join();
    rig.until("voltar ao ar", |r| r.app.transmitting());
    assert!(!rig.app.call.mic.button(false).off);
    assert!(rig.speak("notebook") > 0, "o botão diz ligado");
    rig.act(Action::Leave);
    rig.until("fechar tudo", |r| r.fake.open().is_empty());
}

#[test]
fn ninguem_vai_ao_ar_por_um_microfone_que_nao_escolheu() {
    let mut rig = Rig::new(&[], Some("headset"));
    rig.join();
    rig.until("não achar", |r| r.app.call.mic.missing);
    let slow = ("notebook".to_owned(), 2500);
    rig.slow.delays.lock().unwrap().extend([slow]);
    rig.fake.plug(Direction::Input, "notebook");
    rig.fake.plug(Direction::Input, "mesa");
    rig.fake.refuse("mesa", Some(device::DeviceError::Busy));
    // Escolhe a mesa com o notebook já abrindo sozinho.
    rig.run(1500);
    rig.apply(|p| p.mic_id = Some("mesa".into()));
    rig.until("responder", |r| !r.app.panel.applying);
    assert!(rig.is_open("notebook"));
    assert!(rig.app.panel.errors.contains_key(&Field::Mic));
    assert_eq!(rig.app.prefs().mic_id.as_deref(), Some("headset"));
    assert!(rig.app.call.mic.button(false).off);
    assert_eq!(rig.speak("notebook"), 0);
    rig.act(Action::ToggleMute);
    rig.until("ir ao ar", |r| r.app.transmitting());
    assert!(rig.speak("notebook") > 0, "agora a pessoa pediu");
}

#[test]
fn depois_de_uma_queda_so_volta_ao_ar_com_um_clique() {
    let mut rig = Rig::new(&["headset", "notebook"], None);
    rig.join();
    rig.until("ir ao ar", |r| r.app.transmitting());
    rig.fake.unplug("headset");
    rig.until("trocar", |r| r.app.call.mic.label == "notebook");
    assert!(rig.app.call.mic.button(false).off);
    assert_eq!(rig.speak("notebook"), 0);
    rig.act(Action::ToggleMute);
    assert!(rig.speak("notebook") > 0);

    // Sem nenhum, e depois com um: a mesma coisa.
    rig.fake.unplug("notebook");
    rig.until("acabar", |r| r.app.call.mic.missing);
    rig.fake.plug(Direction::Input, "mesa");
    rig.until("achar", |r| r.app.call.mic.on);
    assert!(rig.app.call.mic.button(false).off);
    assert_eq!(rig.speak("mesa"), 0);
    rig.act(Action::ToggleMute);
    assert!(rig.speak("mesa") > 0);
}

#[test]
fn saida_recusada_volta_pra_de_antes_com_o_motivo() {
    let mut rig = Rig::new(&["notebook"], None);
    rig.join();
    rig.until("ir ao ar", |r| r.app.transmitting());
    rig.fake.plug(Direction::Output, "caixa");
    rig.fake.refuse("caixa", Some(device::DeviceError::Busy));
    rig.apply(|p| p.speaker_id = Some("caixa".into()));
    assert!(rig.app.panel.applying);
    rig.until("responder", |r| !r.app.panel.applying);
    assert!(rig.app.panel.errors.contains_key(&Field::Speaker));
    assert_eq!(rig.app.prefs().speaker_id, None);
    assert!(rig.is_open("fone de ouvido"));
    rig.fake.refuse("caixa", None);
    rig.apply(|p| p.speaker_id = Some("caixa".into()));
    rig.until("responder", |r| !r.app.panel.applying);
    assert_eq!(rig.app.prefs().speaker_id.as_deref(), Some("caixa"));
    assert!(rig.is_open("caixa") && !rig.is_open("fone de ouvido"));
}
