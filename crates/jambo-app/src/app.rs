//! O estado inteiro do app e as três portas dele: `act` (a pessoa fez), `on` (aconteceu) e
//! `tick` (passou o tempo).

use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};

use jambo_core::{
    config::MIN_GROUP_CODE_CHARS,
    sounds::{SoundPick, SoundsView, Which},
    Blob, CoreEvent, GroupView, MemberView, ProfileView,
};

use crate::{
    call::Call,
    cx::Cx,
    io::{
        Action, DeviceError, Effect, Hit, MicTune, NodeCmd, NodeReply, Sound, SoundOf, Ticket,
        View, Whose,
    },
    mic::TEST_WAIT,
    net::{Net, NoticeAction, Step, StepState, WindowsPage},
    problems::{Alerts, ProblemId},
    settings::{Devices, Listed, MySounds, Prefs, Quality, Saved, MAX_VOLUME},
    storage::Loaded,
    tiles::Ui,
    updates::Updates,
    Event,
};

/// Quanto esperar a rede ligar. São até 3 tentativas do programa, com pausa entre elas.
const START_WAIT: Duration = Duration::from_secs(15);

/// Quanto esperar a resposta de um comando do núcleo.
const NODE_WAIT: Duration = Duration::from_secs(20);
const NODE_SILENT: &str = "a parte de rede do app não respondeu";

/// O diagnóstico não espera a lista de aparelhos pra sempre.
const LIST_WAIT: Duration = Duration::from_secs(5);
const DEVICES_WAIT: Duration = Duration::from_secs(10);
const EXPORT_WAIT: Duration = Duration::from_secs(60);

/// Mais jambos que isso de uma pessoa só, nesse tempo, são ignorados.
const FLOOD: (usize, Duration) = (10, Duration::from_secs(4));

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Phase {
    /// Ligando a rede.
    #[default]
    Starting,
    Ready,
    /// Não abriu, ou parou no meio do uso, com o porquê e o que fazer. Separados e com o
    /// título, estão em [`App::failure`].
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailedAt {
    Opening,
    /// O app já funcionava.
    Using,
}

/// Os textos da tela de erro. O detalhe técnico vai só pro registro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failure {
    pub at: FailedAt,
    /// O que houve.
    pub title: &'static str,
    pub why: &'static str,
    /// O que fazer. A tela tem os botões `Action::Restart` e `Action::Quit`.
    pub fix: &'static str,
}

impl Failure {
    /// `silent`: a rede não falhou, só não respondeu a tempo.
    fn new(at: FailedAt, silent: bool) -> Self {
        let title = match at {
            FailedAt::Opening => "O Jambo Talk não conseguiu abrir",
            FailedAt::Using => "O Jambo Talk parou de funcionar",
        };
        let why = match (at, silent) {
            (FailedAt::Opening, false) => "A parte do app que fala com a galera não ligou neste PC. Um antivírus, um firewall ou o disco cheio podem causar isso.",
            (FailedAt::Using, false) => "A parte do app que fala com a galera parou. Foi um erro do app, não seu. Se você estava num canal, saiu dele, e o microfone, a câmera e a tela foram desligados.",
            (_, true) => "A rede demorou demais pra ligar. A internet deste PC pode estar fora do ar ou muito lenta.",
        };
        let fix = match (at, silent) {
            (_, true) => "Confira a internet e clique em \"Tentar de novo\". Se continuar, feche o app e abra outra vez.",
            (FailedAt::Opening, false) => "Clique em \"Tentar de novo\". Se continuar, veja se há espaço no disco e se o antivírus não bloqueou o Jambo Talk, e reinicie o PC.",
            (FailedAt::Using, false) => "Clique em \"Tentar de novo\" e entre no canal outra vez. Se continuar, feche o app e abra de novo.",
        };
        Self {
            at,
            title,
            why,
            fix,
        }
    }
}

/// O que contar quando a parte de rede recusou ou não respondeu.
fn node_error(why: String) -> String {
    if why == NODE_SILENT {
        "A parte de rede do app não respondeu. Tente de novo. Se continuar, feche o app pelo ícone perto do relógio e abra outra vez.".into()
    } else {
        why
    }
}

/// Que tela mostrar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Loading,
    Fatal,
    Start,
    Diagnostics,
    Channels,
}

/// O resultado do que se pediu num formulário: entrada, perfil, código, nome de canal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Form {
    pub busy: bool,
    pub error: Option<String>,
    /// Deu certo: a janelinha pode fechar.
    pub done: bool,
    /// O que contar pra pessoa, se houver.
    pub message: Option<&'static str>,
    step: Option<FormStep>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FormStep {
    /// Tela de entrada: depois do código, o perfil. `test` abre o diagnóstico no fim.
    Start {
        name: String,
        avatar: Option<String>,
        motion: Option<Blob>,
        test: bool,
    },
    Profile {
        test: bool,
    },
    Code(&'static str),
    Name,
}

/// Um ajuste que não deu pra aplicar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    Mic,
    Speaker,
    Cam,
    PttKey,
}

/// A janela de Ajustes. A cópia que a pessoa mexe fica com a interface; aqui fica o que
/// aconteceu com ela.
#[derive(Debug, Default)]
pub struct Panel {
    pub open: bool,
    pub applying: bool,
    pub applied: bool,
    pub errors: BTreeMap<Field, String>,
    /// O aparelho novo, enquanto não se sabe se ele abre.
    mic: Option<Option<String>>,
    cam: Option<Option<String>>,
    pub(crate) speaker: Option<Option<String>>,
    pub(crate) key: bool,
    /// A qualidade da câmera e a da tela que a cópia da interface ainda tem, se mudaram pelo
    /// menu depois que a janela abriu.
    stale: (Option<Quality>, Option<Quality>),
}

/// O teste do microfone em Ajustes.
#[derive(Debug, Default)]
pub struct MicTest {
    ticket: Option<Ticket>,
    /// Até quando esperar ele abrir.
    until: Duration,
    /// Nível de agora, em dB. Desce devagar, pra dar tempo de ler o pico.
    pub level: f32,
    /// Nome do aparelho, quando já abriu.
    pub label: Option<String>,
    pub error: Option<String>,
}

/// A barra do teste vai deste nível (dB) até 0.
const METER_FLOOR: f32 = -80.0;

impl MicTest {
    pub fn running(&self) -> bool {
        self.ticket.is_some()
    }

    fn opening(&self) -> Option<Duration> {
        (self.running() && self.label.is_none()).then_some(self.until)
    }

    /// Onde um nível em dB fica na barra, de 0 a 100.
    pub fn percent(db: f32) -> f32 {
        ((db - METER_FLOOR) / -METER_FLOOR * 100.0).clamp(0.0, 100.0)
    }
}

#[derive(Debug, Default)]
pub struct SoundTest {
    ticket: Option<Ticket>,
    pub error: Option<&'static str>,
}

impl SoundTest {
    pub fn playing(&self) -> bool {
        self.ticket.is_some()
    }
}

#[derive(Debug, Default)]
pub struct Export {
    /// Esperando a lista de aparelhos chegar.
    listing: Option<Duration>,
    /// Gravando, até esta hora.
    writing: Option<Duration>,
    /// O nome do arquivo, na pasta Downloads, ou o motivo da falha, sem ponto final. A frase
    /// em volta, com o que fazer, é da tela.
    pub result: Option<Result<String, String>>,
}

impl Export {
    pub fn busy(&self) -> bool {
        self.writing.is_some() || self.listing.is_some()
    }
}

/// O microfone na tela de diagnóstico.
#[derive(Debug, Default)]
struct MicCheck {
    /// Esperando ele abrir, até esta hora.
    opening: Option<(Ticket, Duration)>,
    result: Option<Result<String, DeviceError>>,
}

/// Um comando do núcleo por vez: um "sair" não pode passar na frente do "entrar".
#[derive(Debug, Default)]
struct Queue {
    waiting: VecDeque<(NodeCmd, u64)>,
    busy: Option<Running>,
}

#[derive(Debug)]
struct Running {
    ticket: Ticket,
    until: Duration,
    cmd: NodeCmd,
    turn: u64,
}

#[derive(Debug)]
pub struct App {
    pub(crate) cx: Cx,
    pub phase: Phase,
    /// Versão instalada agora.
    pub version: String,
    pub profile: ProfileView,
    pub group: GroupView,
    /// Os sons de entrada e saída do grupo.
    pub sounds: SoundsView,
    /// Por que a última troca de som não valeu.
    pub sounds_error: Option<String>,
    /// O que o programa já sabe dos sons do grupo.
    told_sounds: (MySounds, SoundsView, bool),
    pub net: Net,
    /// A lista como veio do núcleo.
    pub(crate) announced: Vec<MemberView>,
    /// Os membros pra mostrar: você, quem está online e quem está offline.
    pub members: Vec<MemberView>,
    pub call: Call,
    pub ui: Ui,
    pub updates: Updates,
    pub form: Form,
    pub panel: Panel,
    pub mic_test: MicTest,
    pub sound_test: SoundTest,
    pub export: Export,
    mic_check: MicCheck,
    /// Até quando esperar a lista de aparelhos.
    devices_until: Option<Duration>,
    /// Pediram pra fechar o programa.
    quitting: bool,
    queue: Queue,
    jambos: BTreeMap<String, VecDeque<Duration>>,
    window_shown: bool,
    start_until: Duration,
    /// A rede já ligou alguma vez desde que o app abriu.
    opened: bool,
    failure: Option<Failure>,
}

impl App {
    /// `now` é um relógio que só anda pra frente, contado de qualquer começo. O mesmo vale
    /// pra `act`, `on` e `tick`.
    pub fn new(loaded: Loaded, version: impl Into<String>, now: Duration) -> (Self, Vec<Effect>) {
        let mut cx = Cx::default();
        cx.now = now;
        cx.saved = loaded.saved;
        cx.unsaved = loaded.unsaved;
        let version = version.into();
        let mut app = Self {
            cx,
            phase: Phase::Starting,
            updates: Updates::of(&version),
            version,
            profile: ProfileView {
                id: String::new(),
                name: None,
                avatar: None,
                banner: None,
                motion: None,
                group_code: None,
                groups: Vec::new(),
            },
            group: GroupView {
                name: "Nosso grupo".into(),
                channels: Vec::new(),
            },
            sounds: SoundsView::default(),
            sounds_error: None,
            told_sounds: Default::default(),
            net: Net::default(),
            announced: Vec::new(),
            members: Vec::new(),
            call: Call::default(),
            ui: Ui::default(),
            form: Form::default(),
            panel: Panel::default(),
            mic_test: MicTest::default(),
            sound_test: SoundTest::default(),
            export: Export::default(),
            mic_check: MicCheck::default(),
            devices_until: None,
            quitting: false,
            queue: Queue::default(),
            jambos: BTreeMap::new(),
            window_shown: true,
            start_until: now + START_WAIT,
            opened: false,
            failure: None,
        };
        if let Some(problem) = loaded.problem {
            app.cx.show(problem);
        }
        app.list_devices();
        app.updates.check(false, &mut app.cx);
        let effects = app.settle();
        (app, effects)
    }

    /// A pessoa fez algo.
    pub fn act(&mut self, action: Action, now: Duration) -> Vec<Effect> {
        self.cx.now = now.max(self.cx.now);
        self.apply_action(action);
        self.settle()
    }

    /// Algo aconteceu fora das regras.
    pub fn on(&mut self, event: Event, now: Duration) -> Vec<Effect> {
        self.cx.now = now.max(self.cx.now);
        self.apply_event(event);
        self.settle()
    }

    /// Passou o tempo. Chame na hora que `next_wake` disser; chamar a mais não faz mal.
    pub fn tick(&mut self, now: Duration) -> Vec<Effect> {
        self.cx.now = now.max(self.cx.now);
        self.settle()
    }

    /// Quando chamar `tick`, se nada acontecer antes.
    pub fn next_wake(&self) -> Option<Duration> {
        let mut wakes = self.call_wakes();
        wakes.push(self.updates.wake());
        if self.phase == Phase::Starting {
            wakes.push(self.start_until);
        }
        wakes.extend(self.net.search_until);
        wakes.extend(self.export.listing);
        wakes.extend(self.mic_test.opening());
        wakes.extend(self.mic_check.opening.map(|(_, until)| until));
        wakes.extend(self.export.writing);
        wakes.extend(self.devices_until);
        wakes.extend(self.queue.busy.as_ref().map(|running| running.until));
        wakes.extend(self.cx.wakes());
        wakes.into_iter().filter(|at| *at > self.cx.now).min()
    }

    // ——— O que a interface lê ———

    pub fn screen(&self) -> Screen {
        match &self.phase {
            Phase::Starting => Screen::Loading,
            Phase::Failed(_) => Screen::Fatal,
            Phase::Ready => {
                let new = self.profile.name.is_none() || self.profile.group_code.is_none();
                match self.ui.view {
                    _ if new => Screen::Start,
                    View::Start => Screen::Start,
                    View::Diagnostics => Screen::Diagnostics,
                    View::Channels => Screen::Channels,
                }
            }
        }
    }

    pub fn alerts(&self) -> &Alerts {
        &self.cx.alerts
    }

    pub fn saved(&self) -> &Saved {
        &self.cx.saved
    }

    pub fn prefs(&self) -> &Prefs {
        &self.cx.saved.prefs
    }

    pub fn devices(&self) -> &Devices {
        &self.cx.devices
    }

    /// Quem está online num canal (pelo id), com você primeiro.
    pub fn in_channel(&self, channel: &str) -> Vec<&MemberView> {
        let inside = |m: &&MemberView| m.online && m.channel.as_deref() == Some(channel);
        self.members.iter().filter(inside).collect()
    }

    pub fn online(&self) -> impl Iterator<Item = &MemberView> {
        self.members.iter().filter(|m| m.online)
    }

    pub fn offline(&self) -> impl Iterator<Item = &MemberView> {
        self.members.iter().filter(|m| !m.online)
    }

    pub fn has_channel(&self, id: &str) -> bool {
        self.group.channels.iter().any(|c| c.id == id)
    }

    /// Nome do canal pelo id.
    pub fn channel_name(&self, id: &str) -> &str {
        let found = self.group.channels.iter().find(|c| c.id == id);
        found.map_or("canal apagado", |c| &c.name)
    }

    /// A linha embaixo do seu nome.
    pub fn my_status(&self) -> &'static str {
        if self.call.deafened {
            return "Áudio desligado";
        }
        self.call.mic.button(false).status.unwrap_or("Online")
    }

    /// A saída escolhida em Ajustes não está conectada: o som vai pela padrão.
    pub fn speaker_missing(&self) -> bool {
        self.cx.speaker_missing()
    }

    /// As etapas do diagnóstico. O resumo delas é `net::summary`.
    pub fn diagnostics(&self) -> Vec<Step> {
        let title = "Microfone";
        let mic = match &self.mic_check.result {
            None => Step::new(title, StepState::Pending, "Testando…"),
            Some(Ok(label)) if label.is_empty() => {
                Step::new(title, StepState::Ok, "Microfone liberado.")
            }
            Some(Ok(label)) => Step::new(title, StepState::Ok, format!("Usando: {label}")),
            Some(Err(error)) => Step::new(title, StepState::Failed, error.mic_text())
                .page((*error == DeviceError::Blocked).then_some(WindowsPage::MicPrivacy)),
        };
        let mut steps = self.net.steps();
        steps.push(mic);
        steps
    }

    // ——— Entradas ———

    fn apply_action(&mut self, action: Action) {
        match action {
            Action::Start {
                name,
                avatar,
                motion,
                code,
            } => self.start(name, avatar, motion, code),
            Action::SaveProfile {
                name,
                avatar,
                banner,
                motion,
            } => {
                let name = name.trim().to_owned();
                if self.begin(FormStep::Profile { test: false }, !name.is_empty()) {
                    self.node(NodeCmd::SaveProfile {
                        name,
                        avatar,
                        banner,
                        motion,
                    });
                }
            }
            Action::SetGroupSound { which, data } => {
                self.sounds_error = None;
                self.node(NodeCmd::SetSound { which, data });
            }
            Action::SetMySound { which, data } => {
                self.cx.saved.my_sounds.set(which, data);
                self.cx.unsaved = true;
            }
            Action::HearSound {
                which,
                from,
                volume,
            } => {
                self.cx.play_at(Sound::Hear(from, which), volume);
            }
            Action::UseCode { code, created } => self.use_code(&code, created),
            Action::ForgetGroup(code) => {
                let done = "Pronto, o grupo e o código dele saíram deste PC.";
                if self.begin(FormStep::Code(done), true) {
                    self.node(NodeCmd::ForgetGroup(code));
                }
            }
            Action::CreateChannel(name) => self.name_form(&name, NodeCmd::CreateChannel),
            Action::RenameChannel { id, name } => {
                self.name_form(&name, |name| NodeCmd::RenameChannel { id, name });
            }
            Action::DeleteChannel(id) => {
                if self.begin(FormStep::Name, true) {
                    self.node(NodeCmd::DeleteChannel(id));
                }
            }
            Action::RenameGroup(name) => self.name_form(&name, NodeCmd::RenameGroup),
            Action::ClearForm => {
                if !self.form.busy {
                    self.form = Form::default();
                }
            }

            Action::Join(channel) => self.join(channel),
            Action::Leave => {
                self.ui.collapse();
                self.leave();
            }
            Action::ToggleMute => self.toggle_mute(),
            Action::ToggleDeafen => self.toggle_deafen(),
            Action::ToggleCam => self.toggle_cam(),
            Action::ToggleScreen => self.toggle_screen(),
            Action::ShareScreen { source, sound } => self.share_screen(source, sound),
            Action::CancelPicker => self.call.picker = None,
            Action::DismissScreenNote => self.dismiss_screen_note(),
            Action::SetCamQuality(quality) => {
                let before = std::mem::replace(&mut self.cx.saved.prefs.cam_quality, quality);
                self.panel.stale.0.get_or_insert(before);
                self.cx.unsaved = true;
            }
            Action::SetScreenQuality(quality) => {
                let before = std::mem::replace(&mut self.cx.saved.prefs.screen_quality, quality);
                self.panel.stale.1.get_or_insert(before);
                self.cx.unsaved = true;
            }
            Action::Watch { id, kind, on } => self.watch(id, kind, on),
            Action::Reconnect(id) => {
                if self.call.links.contains_key(&id) {
                    self.cx.send(Effect::Reconnect(id));
                }
            }
            Action::Throw(hit) => self.throw(&hit),

            Action::SetVolume { id, of, volume } => self.set_volume(id, of, volume),
            Action::GrabVolume(id) => self.remember_volume(&id),
            Action::ToggleScreenMute(id) => {
                let volume = if self.cx.saved.live_volume_of(&id) > 0.0 {
                    self.remember_volume(&id);
                    0.0
                } else {
                    let before = self.cx.saved.live_before_mute.get(&id);
                    before.copied().unwrap_or(1.0)
                };
                self.set_volume(id, SoundOf::Screen, volume);
            }
            Action::ToggleClean(id) => {
                let all = &mut self.cx.saved.cleaned;
                if !all.remove(&id) {
                    all.insert(id);
                }
                self.cx.unsaved = true;
            }

            Action::Select(id) => {
                self.ui.picked = Some(id.clone());
                if self.prefs().join_on_click {
                    self.join(id);
                }
            }
            Action::Show(view) => self.show_view(view),
            Action::OpenTile(key) => self.open_tile(key),
            Action::OpenPerson(id) => self.open_person(&id),
            Action::ToggleExpanded => self.toggle_expanded(),
            Action::ToggleDivided => self.toggle_divided(),
            Action::Collapse => self.ui.collapse(),
            Action::ToggleMembers => self.flip(|s| &mut s.members_open),
            Action::ToggleStrip => self.flip(|s| &mut s.strip_open),
            Action::ToggleOnlySharing => self.flip(|s| &mut s.only_sharing),
            Action::ToggleBasket => self.toggle_basket(),

            Action::OpenSettings => {
                self.panel.open = true;
                self.panel.stale = (None, None); // A cópia começa do que vale agora.
                self.list_devices();
            }
            Action::CloseSettings => {
                self.panel.open = false;
                self.panel.stale = (None, None);
                self.edited();
                self.stop_mic_test();
                self.mic_test.error = None;
                self.sounds_error = None;
                self.sound_test = SoundTest::default();
            }
            Action::Apply(next) => self.apply_prefs(*next),
            Action::EditSettings => self.edited(),
            Action::TestMic { device, tune } => {
                self.stop_mic_test();
                let ticket = self.cx.ticket();
                self.mic_test = MicTest {
                    ticket: Some(ticket),
                    until: self.cx.now + TEST_WAIT,
                    level: METER_FLOOR,
                    ..MicTest::default()
                };
                self.cx.send(Effect::OpenMicTest {
                    ticket,
                    device,
                    tune,
                });
            }
            Action::TuneMicTest(tune) => {
                if let Some(ticket) = self.mic_test.ticket {
                    self.cx.send(Effect::TuneMicTest { ticket, tune });
                }
            }
            Action::StopMicTest => self.stop_mic_test(),
            Action::TestSound(speaker) => {
                let wait = self.cx.play_on(Sound::Test, speaker, 1.0);
                self.sound_test = SoundTest {
                    ticket: Some(wait.ticket),
                    error: None,
                };
            }
            Action::CheckUpdate => self.updates.check(true, &mut self.cx),
            Action::InstallUpdate => self.updates.install(&mut self.cx),
            Action::OpenLogs => self.cx.send(Effect::OpenLogs),
            Action::OpenWindows(page) => self.cx.send(Effect::OpenWindows(page)),
            Action::ExportDiagnostics => {
                if !self.export.busy() {
                    self.export.result = None;
                    self.export.listing = Some(self.cx.now + LIST_WAIT);
                    self.list_devices();
                }
            }

            Action::CloseAlert(id) => self.cx.alerts.close(id, self.cx.now),
            Action::DismissNotice => self.net.dismiss(),
            Action::Notice(NoticeAction::OpenClock) => {
                self.cx.send(Effect::OpenWindows(WindowsPage::Clock));
            }
            Action::Notice(NoticeAction::Retry) => self.recheck(),
            Action::Notice(NoticeAction::Details) => self.show_view(View::Diagnostics),
            Action::TestAgain => {
                self.recheck();
                self.check_mic();
            }

            Action::Restart => {
                if matches!(self.phase, Phase::Failed(_)) {
                    self.phase = Phase::Starting;
                    self.start_until = self.cx.now + START_WAIT;
                    self.cx.send(Effect::StartNode);
                }
            }
            Action::Quit => {
                self.shut_all();
                self.quitting = true;
            }
        }
    }

    fn apply_event(&mut self, event: Event) {
        match event {
            Event::NodeReady {
                profile,
                group,
                members,
                report,
            } => {
                if self.phase != Phase::Ready {
                    self.phase = Phase::Ready;
                    self.opened = true;
                    self.queue.busy = None;
                    self.publish_again();
                }
                self.profile = profile;
                self.group = group;
                self.announced = members;
                self.net.apply(report, self.cx.now);
            }
            Event::NodeFailed(why) => {
                self.fail(false);
                tracing::error!("a rede do app parou: {why}");
                // A tela de erro cobre os botões: nada pode ficar ligado atrás dela.
                self.shut_all();
                if self.form.busy {
                    self.form = Form::default();
                }
            }
            Event::NodeDone { ticket, result } => self.node_done(ticket, result),
            Event::Core(event) => self.core(event),
            Event::Internet(on) => {
                let back = on && !self.net.internet;
                self.net.internet = on;
                if back {
                    // Procura agora, sem esperar a próxima tentativa.
                    self.recheck();
                }
            }

            Event::Link {
                id,
                state,
                attempts,
            } => self.link(id, state, attempts),
            Event::LinkGone(id) => self.link_gone(&id),
            Event::Measure {
                id,
                measure,
                numbers,
            } => self.measured(&id, measure, numbers),
            Event::Peer { id, state } => self.peer(id, state),
            Event::Jambo { from, hit } => self.jambo(from, hit),
            Event::Video { id, kind, on } => self.picture(id, kind, on),
            Event::Sending { id, sending } => self.sending(id, sending),
            Event::Unreadable { id, kind, on } => self.unreadable(id, kind, on),
            Event::OpenTwice(id) => self.open_twice(id),

            Event::Mic(event) => self.call.mic.on_device(event, &mut self.cx),
            Event::Speaker(event) => self.speaker(event),
            Event::MicTestOpened { ticket, result } => self.mic_test_opened(ticket, result),
            Event::MicTestLost { ticket, error } => {
                if self.mic_test.ticket == Some(ticket) {
                    self.stop_mic_test();
                    self.mic_test.error = Some(error.mic_text());
                }
            }
            Event::MicTestLevel(db) => {
                if self.mic_test.label.is_some() {
                    self.mic_test.level = db.max(self.mic_test.level - 4.0);
                }
            }
            Event::Levels(levels) => self.levels(levels),
            Event::SoundDone { ticket, result } => self.sound_done(ticket, result),
            Event::Devices(devices) => {
                self.devices_until = None;
                if devices.is_whole() {
                    self.cx.alerts.solved(ProblemId::DeviceList);
                } else {
                    // Vem também sem ninguém pedir, a cada aparelho plugado.
                    self.cx.alerts.report(ProblemId::DeviceList, self.cx.now);
                }
                self.find_old_devices(&devices);
                self.cx.devices.update(devices);
                if self.export.listing.is_some() {
                    self.write_export();
                }
            }

            Event::Screens(found) => self.screens(found),
            Event::CaptureOpened { ticket, silence } => self.capture_opened(ticket, silence),
            Event::CaptureFailed { ticket, error } => self.capture_failed(ticket, &error),
            Event::CaptureLost { ticket, error } => self.capture_lost(ticket, &error),
            Event::CapturePaused { ticket, why } => self.capture_paused(ticket, Some(why)),
            Event::CaptureResumed(ticket) => self.capture_paused(ticket, None),
            Event::Encoder { ticket, on_card } => self.encoder(ticket, on_card),
            Event::Frames { ticket, came, sent } => self.frames(ticket, came, sent),
            Event::ScreenSilenced { ticket, why } => self.screen_silenced(ticket, why),

            Event::KeyHeld { ticket, result } => self.key_held(ticket, result),
            Event::KeyReleased { ticket, result } => self.key_released(ticket, result),
            Event::Key { down } => self.key(down),

            Event::WindowShown(shown) => {
                self.window_shown = shown;
                self.call.audience.window_shown(shown, self.cx.now);
            }
            Event::SettingsSaved(result) => self.cx.save_done(result),
            Event::UpdatePublished(version) => {
                if let Some(release) = self.updates.published(&version) {
                    self.node(NodeCmd::TellRelease(release));
                }
            }
            Event::UpdateFound(found) => self.updates.found(found, &mut self.cx),
            Event::UpdateProgress(part) => self.updates.progress(part, &self.cx),
            Event::UpdateDownloaded(result) => self.updates.downloaded(result, &mut self.cx),
            Event::InstallFailed(why) => self.updates.install_failed(&why),
            Event::Exported(result) => self.exported(result),
            Event::Problem(id) => self.cx.alerts.report(id, self.cx.now),
            Event::Solved(id) => self.cx.alerts.solved(id),
        }
    }

    /// O que dizer na tela de erro. `None` fora dela.
    pub fn failure(&self) -> Option<Failure> {
        self.failure
            .filter(|_| matches!(self.phase, Phase::Failed(_)))
    }

    fn fail(&mut self, silent: bool) {
        let at = if self.opened {
            FailedAt::Using
        } else {
            FailedAt::Opening
        };
        let failure = Failure::new(at, silent);
        self.phase = Phase::Failed(format!("{} {}", failure.why, failure.fix));
        self.failure = Some(failure);
    }

    fn core(&mut self, event: CoreEvent) {
        match event {
            CoreEvent::Presence(members) => self.announced = members,
            CoreEvent::Net(status) => self.net.status = status,
            CoreEvent::Report(report) => self.net.apply(report, self.cx.now),
            CoreEvent::Group(group) => self.group = group,
            CoreEvent::Sounds(sounds) => self.sounds = sounds,
            CoreEvent::Release(release) => self.updates.heard(release, self.cx.now),
            CoreEvent::Problem(problem) => self.cx.show(problem.into()),
            // Mensagens do WebRTC: só a versão antiga manda.
            _ => {}
        }
    }

    fn sound_done(&mut self, ticket: Ticket, result: Result<(), String>) {
        if !self.cx.played(ticket) {
            return; // Passou do prazo, e já se avisou.
        }
        if self.sound_test.ticket.take_if(|t| *t == ticket).is_some() {
            self.sound_test.error = result.err().map(|err| {
                tracing::warn!("teste do som: {err}");
                "O som não saiu. Veja se a saída está conectada e sem mudo no Windows, e teste de novo."
            });
        } else {
            self.call.mic.sound_done(ticket, &mut self.cx);
            self.cx.outcome(ProblemId::Sounds, result);
        }
    }

    /// Cala, fecha e sai de tudo na hora: o app vai fechar, ou a rede dele parou.
    fn shut_all(&mut self) {
        self.stop_mic_test();
        if let Some((ticket, _)) = self.mic_check.opening.take() {
            self.cx.send(Effect::CloseMicTest(ticket));
        }
        let in_call = self.call.channel.is_some() || self.call.joining.is_some();
        self.ui.collapse();
        self.call.turn += 1;
        self.call.joining = None;
        self.call.mic.release(None, &mut self.cx);
        if in_call {
            self.disconnect();
        }
        // Só interessa sair do canal, e sem esperar por ninguém.
        self.queue.waiting.retain(|(cmd, _)| *cmd == NodeCmd::Leave);
        self.queue.busy = None;
    }

    fn settle(&mut self) -> Vec<Effect> {
        let now = self.cx.now;
        if self.phase == Phase::Starting && self.start_until <= now {
            tracing::error!("a rede do app não ligou a tempo");
            self.fail(true);
        }
        while let Some(ticket) = self.cx.late_sound() {
            self.sound_done(ticket, Err("não respondeu".into()));
        }
        let late = self.queue.busy.as_ref().filter(|r| r.until <= now);
        if let Some(ticket) = late.map(|running| running.ticket) {
            self.node_done(ticket, Err(NODE_SILENT.into()));
        }
        self.net.tick(now);
        self.updates.tick(&mut self.cx);
        self.late_tests();
        self.tell_sounds();
        self.settle_call();
        self.pump();
        let quit = std::mem::take(&mut self.quitting);
        self.cx.save(quit);
        if quit {
            self.cx.send(Effect::Quit);
        }
        std::mem::take(&mut self.cx.out)
    }

    /// Conta pro programa que sons tocar, antes de qualquer aviso que os use.
    fn tell_sounds(&mut self) {
        let (mine, on) = (&self.cx.saved.my_sounds, self.prefs().group_sounds);
        let told = &self.told_sounds;
        if told.0 == *mine && told.1 == self.sounds && told.2 == on {
            return;
        }
        let mine = mine.clone();
        self.told_sounds = (mine.clone(), self.sounds.clone(), on);
        let data = |pick: &Option<SoundPick>| pick.as_ref().and_then(|pick| pick.data.clone());
        self.cx.send(Effect::ChosenSounds {
            mine,
            enter: data(&self.sounds.enter),
            leave: data(&self.sounds.leave),
            on,
        });
    }

    /// De quem é o som que toca nesse aviso com `group` ligado ou não. `None` é o do app: um do
    /// grupo que ainda não chegou não conta.
    pub fn sound_from(&self, which: Which, group: bool) -> Option<Whose> {
        if self.cx.saved.my_sounds.of(which).is_some() {
            return Some(Whose::Mine);
        }
        let pick = match which {
            Which::Enter => &self.sounds.enter,
            Which::Leave => &self.sounds.leave,
        };
        let here = pick.as_ref().is_some_and(|pick| pick.data.is_some());
        (group && here).then_some(Whose::Group)
    }

    // ——— Núcleo ———

    pub(crate) fn node(&mut self, cmd: NodeCmd) {
        self.queue.waiting.push_back((cmd, self.call.turn));
    }

    fn pump(&mut self) {
        // Com a rede parada, só o "sair" ainda vale a tentativa.
        let leaving = self.queue.waiting.front();
        let leaving = leaving.is_some_and(|(cmd, _)| *cmd == NodeCmd::Leave);
        if self.queue.busy.is_some() || (self.phase != Phase::Ready && !leaving) {
            return;
        }
        while let Some((cmd, turn)) = self.queue.waiting.pop_front() {
            // A pessoa já desistiu de entrar.
            if matches!(cmd, NodeCmd::Join(_)) && turn != self.call.turn {
                continue;
            }
            let ticket = self.cx.ticket();
            self.cx.send(Effect::Node {
                ticket,
                cmd: cmd.clone(),
            });
            self.queue.busy = Some(Running {
                ticket,
                until: self.cx.now + NODE_WAIT,
                cmd,
                turn,
            });
            return;
        }
    }

    fn node_done(&mut self, ticket: Ticket, result: Result<NodeReply, String>) {
        let Some(running) = self.queue.busy.take_if(|r| r.ticket == ticket) else {
            // Passou do prazo. Mesmo assim, o perfil que o núcleo tem é este.
            if let Ok(NodeReply::Profile(profile)) = result {
                self.profile = profile;
            }
            return;
        };
        let (cmd, turn) = (running.cmd, running.turn);
        let current = turn == self.call.turn;
        let done = || result.clone().map(|_| ());
        match cmd {
            NodeCmd::Join(channel) if current => match result {
                Ok(_) => self.joined(channel),
                Err(why) => self.not_joined(&why),
            },
            NodeCmd::Join(_) => {}
            NodeCmd::Leave => self.cx.outcome(ProblemId::Leave, done()),
            NodeCmd::Media { .. } => self.published(done()),
            NodeCmd::Recheck => self.cx.outcome(ProblemId::NetTest, done()),
            NodeCmd::TellRelease(_) => {}
            NodeCmd::SetCode(_)
            | NodeCmd::ForgetGroup(_)
            | NodeCmd::SaveProfile { .. }
            | NodeCmd::CreateChannel(_)
            | NodeCmd::RenameChannel { .. }
            | NodeCmd::DeleteChannel(_)
            | NodeCmd::RenameGroup(_) => self.form_done(result.map_err(node_error)),
            NodeCmd::SetSound { .. } => self.sounds_error = result.err().map(node_error),
        }
    }

    fn recheck(&mut self) {
        self.net.restart_search(self.cx.now);
        self.node(NodeCmd::Recheck);
    }

    // ——— Formulários ———

    fn begin(&mut self, step: FormStep, valid: bool) -> bool {
        if self.form.busy || !valid {
            return false;
        }
        self.form = Form {
            busy: true,
            step: Some(step),
            ..Form::default()
        };
        true
    }

    fn name_form(&mut self, name: &str, cmd: impl FnOnce(String) -> NodeCmd) {
        let name = name.trim().to_owned();
        if self.begin(FormStep::Name, !name.is_empty()) {
            self.node(cmd(name));
        }
    }

    fn start(&mut self, name: String, avatar: Option<String>, motion: Option<Blob>, code: String) {
        let code_ok = code.trim().chars().count() >= MIN_GROUP_CODE_CHARS;
        let current = self.profile.group_code.as_deref();
        let returning = self.profile.name.is_some() && current.is_some();
        let switching = returning && current != Some(code.trim());
        // Primeira vez ou grupo novo: testa a conexão antes de ir pros canais.
        let step = FormStep::Start {
            name: name.trim().to_owned(),
            avatar,
            motion,
            test: !returning || switching,
        };
        if self.begin(step, code_ok && !name.trim().is_empty()) {
            if switching {
                self.leave();
            }
            self.node(NodeCmd::SetCode(code));
        }
    }

    fn use_code(&mut self, code: &str, created: bool) {
        let same = self.profile.group_code.as_deref() == Some(code.trim());
        let done = if same {
            "Você já estava neste grupo. Recomecei a busca pela galera."
        } else if created {
            "Grupo criado. Copie o código e mande pra galera."
        } else {
            "Pronto, procurando a galera desse grupo. Se ninguém aparecer, confira se o código é igual ao deles."
        };
        let ok = code.trim().chars().count() >= MIN_GROUP_CODE_CHARS;
        if self.begin(FormStep::Code(done), ok) {
            if !same {
                self.leave();
            }
            self.node(NodeCmd::SetCode(code.to_owned()));
        }
    }

    fn form_done(&mut self, result: Result<NodeReply, String>) {
        let step = self.form.step.take();
        match result {
            Err(why) => {
                self.form = Form {
                    error: Some(why),
                    ..Form::default()
                };
                return;
            }
            Ok(NodeReply::Profile(profile)) => self.profile = profile,
            // Mostra o canal que a pessoa acabou de criar.
            Ok(NodeReply::Channel(id)) => self.ui.picked = Some(id),
            Ok(NodeReply::Done) => {}
        }
        if let Some(FormStep::Start {
            name,
            avatar,
            motion,
            test,
        }) = step
        {
            self.form.step = Some(FormStep::Profile { test });
            // A tela de entrada não mexe no banner.
            let banner = self.profile.banner.clone();
            self.node(NodeCmd::SaveProfile {
                name,
                avatar,
                banner,
                motion,
            });
            return;
        }
        self.form = Form {
            done: true,
            message: match step {
                Some(FormStep::Code(text)) => Some(text),
                _ => None,
            },
            ..Form::default()
        };
        if step == Some(FormStep::Profile { test: true }) {
            self.show_view(View::Diagnostics);
        } else if matches!(step, Some(FormStep::Profile { .. })) && self.ui.view == View::Start {
            self.show_view(View::Channels);
        }
    }

    // ——— Telas ———

    fn show_view(&mut self, view: View) {
        if view == View::Diagnostics {
            self.check_mic();
        }
        self.ui.view = view;
    }

    fn flip(&mut self, which: impl FnOnce(&mut Saved) -> &mut bool) {
        let value = which(&mut self.cx.saved);
        *value = !*value;
        self.cx.unsaved = true;
    }

    fn set_volume(&mut self, id: String, of: SoundOf, volume: f32) {
        let all = match of {
            SoundOf::Voice => &mut self.cx.saved.volumes,
            SoundOf::Screen => &mut self.cx.saved.live_volumes,
        };
        // 100% é o normal: não precisa ficar guardado.
        let volume = volume.clamp(0.0, MAX_VOLUME);
        let before = if volume == 1.0 {
            all.remove(&id)
        } else {
            all.insert(id, volume)
        };
        if before.unwrap_or(1.0) != volume {
            self.cx.unsaved = true;
        }
    }

    /// Guarda o volume da tela, pra religar no mesmo lugar. Zero não conta.
    fn remember_volume(&mut self, id: &str) {
        let volume = self.cx.saved.live_volume_of(id);
        let all = &mut self.cx.saved.live_before_mute;
        if volume > 0.0 && all.insert(id.to_owned(), volume) != Some(volume) {
            self.cx.unsaved = true;
        }
    }

    // ——— Jambos ———

    fn throw(&mut self, hit: &Hit) {
        if self.prefs().jambos && self.call.channel.is_some() && valid(hit) {
            self.cx.send(Effect::Toss(hit.clone()));
        }
    }

    fn jambo(&mut self, from: String, hit: Hit) {
        let wanted = self.prefs().jambos && self.window_shown;
        if !wanted || !self.call.links.contains_key(&from) || !valid(&hit) {
            return;
        }
        let (count, time) = FLOOD;
        let now = self.cx.now;
        let recent = self.jambos.entry(from.clone()).or_default();
        recent.retain(|at| now < *at + time);
        if recent.len() < count {
            recent.push_back(now);
            self.cx.send(Effect::ShowJambo { from, hit });
        }
    }

    // ——— Ajustes ———

    fn edited(&mut self) {
        if !self.panel.applying {
            self.panel.applied = false;
            self.panel.errors.clear();
        }
    }

    /// Aplica de uma vez o que mudou em Ajustes, na chamada ou fora dela. Cada parte que
    /// falha continua como estava, com o motivo em `panel.errors`.
    fn apply_prefs(&mut self, next: Prefs) {
        if self.panel.applying {
            return;
        }
        self.panel.errors.clear();
        (self.panel.applying, self.panel.applied) = (true, false);

        let now = self.prefs().clone();
        // O que mudou pelo menu com a janela aberta não volta: a cópia dela é de antes.
        let mut next = next;
        if self.panel.stale.0 == Some(next.cam_quality) {
            next.cam_quality = now.cam_quality;
        }
        if self.panel.stale.1 == Some(next.screen_quality) {
            next.screen_quality = now.screen_quality;
        }
        if next.mic_id != now.mic_id {
            self.panel.mic = Some(next.mic_id.clone());
            self.call.mic.pick(next.mic_id.clone(), &mut self.cx);
        }
        let speaker = next.speaker_id.as_deref();
        let speaker_ok = !self.cx.devices.speaker_missing(speaker);
        if next.speaker_id != now.speaker_id {
            if speaker_ok {
                self.panel.speaker = Some(next.speaker_id.clone());
            } else {
                let text = DeviceError::Gone.speaker_text();
                self.panel.errors.insert(Field::Speaker, text);
            }
        }
        if let Some(old) = &mut self.cx.saved.old_devices {
            // Escolheu agora: a escolha da versão antiga já não interessa.
            old.mic.take_if(|_| next.mic_id != now.mic_id);
            old.cam.take_if(|_| next.cam_id != now.cam_id);
            old.speaker.take_if(|_| next.speaker_id != now.speaker_id);
        }
        let cam_on = self.call.cam.live.is_some() || self.call.cam.pending.is_some();
        let swap_cam = next.cam_id != now.cam_id && cam_on;
        let key_changed = next.voice_mode != now.voice_mode || next.ptt_key != now.ptt_key;

        let mut saved = Saved {
            prefs: Prefs {
                mic_id: now.mic_id,
                speaker_id: now.speaker_id,
                cam_id: if swap_cam {
                    now.cam_id
                } else {
                    next.cam_id.clone()
                },
                ..next
            },
            ..self.cx.saved.clone()
        };
        saved.fit();
        self.cx.saved = saved;
        self.cx.unsaved = true;
        if swap_cam {
            self.panel.cam = Some(next.cam_id.clone());
            if let Some(ticket) = self.call.cam.drop_pending() {
                self.cx.send(Effect::CloseCapture(ticket));
            }
            self.open_cam(next.cam_id, true);
        }
        if key_changed {
            self.panel.key = self.retry_key();
        }
        if !self.prefs().jambos {
            self.cx.send(Effect::ClearJambos);
        }
    }

    pub(crate) fn cam_applied(&mut self, result: Result<(), String>) {
        let Some(device) = self.panel.cam.take() else {
            return;
        };
        match result {
            Ok(()) => {
                self.cx.saved.prefs.cam_id = device;
                self.cx.unsaved = true;
            }
            Err(text) => drop(self.panel.errors.insert(Field::Cam, text)),
        }
    }

    /// A saída escolhida em Ajustes abriu, ou não.
    pub(crate) fn speaker_applied(&mut self, result: Result<(), String>) {
        let Some(device) = self.panel.speaker.take() else {
            return;
        };
        match result {
            Ok(()) => {
                self.cx.saved.prefs.speaker_id = device;
                self.cx.unsaved = true;
            }
            Err(text) => drop(self.panel.errors.insert(Field::Speaker, text)),
        }
    }

    /// Junta as respostas do que os Ajustes pediram.
    pub(crate) fn settle_panel(&mut self) {
        if let Some(answer) = self.call.mic.answer.take() {
            if let Some(device) = self.panel.mic.take() {
                match answer {
                    Ok(()) => {
                        self.cx.saved.prefs.mic_id = device;
                        self.cx.unsaved = true;
                    }
                    Err(text) => drop(self.panel.errors.insert(Field::Mic, text)),
                }
            }
        }
        if !self.call.mic.sounding() {
            // Fora da chamada ela não abre: basta estar conectada, e isso já se viu.
            self.speaker_applied(Ok(()));
        }
        if self.panel.key {
            if self.call.channel.is_none() {
                self.panel.key = false; // Saiu do canal: a tecla fica pra próxima entrada.
            } else if let Some(answer) = self.call.key_answer.take() {
                self.panel.key = false;
                if let Err(text) = answer {
                    self.panel.errors.insert(Field::PttKey, text);
                }
            }
        }
        let panel = &mut self.panel;
        let waiting = panel.mic.is_some() || panel.speaker.is_some() || panel.cam.is_some();
        if panel.applying && !waiting && !panel.key {
            (panel.applying, panel.applied) = (false, true);
        }
    }

    /// O resultado do "Aplicar", no pé da janela.
    pub fn apply_text(&self) -> Option<String> {
        let panel = &self.panel;
        if panel.applying {
            return Some("Aplicando…".into());
        }
        if !panel.applied {
            return None;
        }
        Some(match panel.errors.len() {
            0 if self.call.mic.label.is_empty() => "Aplicado.".into(),
            0 => format!("Aplicado. Microfone: {}", self.call.mic.label),
            1 => "Uma mudança não foi aplicada: o motivo está em vermelho.".into(),
            n => format!("{n} mudanças não foram aplicadas: o motivo está em vermelho."),
        })
    }

    /// Na primeira abertura depois da troca: reconhece os aparelhos escolhidos na versão
    /// com navegador. Uma lista que falhou fica pra próxima.
    fn find_old_devices(&mut self, listed: &Listed) {
        let Some(mut old) = self.cx.saved.old_devices.clone() else {
            return;
        };
        let found = old.find(listed);
        let left = (!old.is_spent()).then_some(old);
        if left == self.cx.saved.old_devices {
            return;
        }
        self.cx.saved.old_devices = left;
        self.cx.unsaved = true;
        let prefs = &mut self.cx.saved.prefs;
        let mic_found = prefs.mic_id.is_none() && found.mic.is_some();
        prefs.mic_id = prefs.mic_id.take().or(found.mic);
        prefs.cam_id = prefs.cam_id.take().or(found.cam);
        prefs.speaker_id = prefs.speaker_id.take().or(found.speaker);
        if mic_found && self.call.mic.in_call() {
            // A saída troca sozinha. Se ele não abrir, o de agora continua.
            let device = self.cx.saved.prefs.mic_id.clone();
            self.call.mic.pick(device, &mut self.cx);
        }
        if found.lost {
            self.cx.show(ProblemId::DevicesLost);
        }
    }

    fn list_devices(&mut self) {
        self.devices_until = Some(self.cx.now + DEVICES_WAIT);
        self.cx.send(Effect::ListDevices);
    }

    // ——— Testes e diagnóstico ———

    fn stop_mic_test(&mut self) {
        if let Some(ticket) = self.mic_test.ticket {
            self.cx.send(Effect::CloseMicTest(ticket));
            self.mic_test = MicTest::default();
        }
    }

    fn check_mic(&mut self) {
        if let Some((ticket, _)) = self.mic_check.opening.take() {
            self.cx.send(Effect::CloseMicTest(ticket));
        }
        let ticket = self.cx.ticket();
        self.mic_check = MicCheck {
            opening: Some((ticket, self.cx.now + TEST_WAIT)),
            result: None,
        };
        self.cx.send(Effect::OpenMicTest {
            ticket,
            device: None,
            tune: MicTune::RAW,
        });
    }

    fn mic_test_opened(&mut self, ticket: Ticket, result: Result<String, DeviceError>) {
        let checking = &mut self.mic_check.opening;
        if checking.take_if(|(t, _)| *t == ticket).is_some() {
            // Só conferindo: fecha logo em seguida.
            if result.is_ok() {
                self.cx.send(Effect::CloseMicTest(ticket));
            }
            self.mic_check.result = Some(result);
        } else if self.mic_test.ticket == Some(ticket) {
            match result {
                Ok(label) => self.mic_test.label = Some(label),
                Err(error) => {
                    self.mic_test = MicTest::default();
                    self.mic_test.error = Some(error.mic_text());
                }
            }
        } else if !self.call.mic.checked(ticket, &result, &mut self.cx) && result.is_ok() {
            self.cx.send(Effect::CloseMicTest(ticket)); // Já não interessa a ninguém.
        }
    }

    fn late_tests(&mut self) {
        let now = self.cx.now;
        if self.devices_until.take_if(|until| *until <= now).is_some() {
            self.cx.show(ProblemId::DeviceList);
        }
        if self.export.listing.is_some_and(|until| until <= now) {
            self.write_export();
        }
        if self.export.writing.is_some_and(|until| until <= now) {
            self.exported(Err("O arquivo não ficou pronto a tempo".into()));
        }
        // Um driver travado pode nunca responder.
        let late = self.mic_check.opening.take_if(|(_, until)| *until <= now);
        if let Some((ticket, _)) = late {
            self.cx.send(Effect::CloseMicTest(ticket));
            self.mic_check.result = Some(Err(DeviceError::NoAnswer));
        }
        if self.mic_test.opening().is_some_and(|until| until <= now) {
            self.stop_mic_test();
            self.mic_test.error = Some(DeviceError::NoAnswer.mic_text());
        }
    }

    fn write_export(&mut self) {
        self.export.listing = None;
        self.export.writing = Some(self.cx.now + EXPORT_WAIT);
        let text = self.export_text();
        self.cx.send(Effect::Export(text));
    }

    fn exported(&mut self, result: Result<String, String>) {
        self.export.writing = None;
        let result = result.map_err(|why| why.trim_end_matches('.').to_owned());
        self.export.result = Some(result);
    }

    /// A parte do diagnóstico que só as regras sabem. Quem grava põe a data, a versão do
    /// Windows e os logs.
    pub(crate) fn export_text(&self) -> String {
        let yes = |on: bool, no: &'static str| if on { "sim" } else { no };
        let list = |devices: &[crate::settings::Device], chosen: &Option<String>| {
            if devices.is_empty() {
                return "  (nenhum)".to_owned();
            }
            let line = |d: &crate::settings::Device| {
                let mark = if chosen.as_ref() == Some(&d.id) {
                    "*"
                } else {
                    "-"
                };
                format!("  {mark} {}", d.name)
            };
            devices.iter().map(line).collect::<Vec<_>>().join("\n")
        };
        let prefs = self.prefs();
        let devices = &self.cx.devices;
        // Os ids de aparelho não dizem nada a ninguém.
        let shown = Prefs {
            mic_id: None,
            cam_id: None,
            speaker_id: None,
            ..prefs.clone()
        };
        let mic = match self.call.mic.label.as_str() {
            "" => "nenhum",
            label => label,
        };
        [
            format!("Versão: {}", self.version),
            format!("Na chamada: {}", yes(self.call.channel.is_some(), "não")),
            format!("Microfone em uso: {mic}"),
            format!(
                "Saída escolhida está conectada: {}",
                yes(!self.speaker_missing(), "não, usando a padrão")
            ),
            String::new(),
            "* marca o escolhido em Ajustes. Sem marca, é o padrão do Windows.".into(),
            format!("Microfones:\n{}", list(&devices.mics, &prefs.mic_id)),
            format!(
                "Saídas de som:\n{}",
                list(&devices.speakers, &prefs.speaker_id)
            ),
            format!("Câmeras:\n{}", list(&devices.cams, &prefs.cam_id)),
            String::new(),
            format!("Ajustes: {}", json(&shown)),
            format!("Conexão: {}", json(&self.net.report)),
        ]
        .join("\n")
    }
}

fn json(value: &impl serde::Serialize) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|err| format!("({err})"))
}

fn valid(hit: &Hit) -> bool {
    [hit.x, hit.y].iter().all(|part| (0.0..=1.0).contains(part))
}
