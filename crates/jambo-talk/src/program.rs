//! O programa sem a janela: recebe o que a pessoa fez e o que aconteceu, passa pras regras e
//! executa o que elas mandam. Vive na thread das telas, e nada aqui espera.
//!
//! A janela de verdade (`window.rs`) e os testes usam ele do mesmo jeito: `send` pra uma
//! mensagem das telas, `collect` pros recados das outras threads.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use iced::Task;
use jambo_app::{
    problems::ProblemId, settings::Listed, storage::Loaded, storage::Store, Action, App, Effect,
    Event, Ticket, Video,
};
use jambo_media::device::Direction;
use jambo_pc::{
    update::{Found, Installer, Updater},
    usage::Meter,
};
use jambo_ui::{Answer, Ask, Message, Output, SoundTrouble, Ui, Usage};
use jambo_video::{Engine, Graphics};

use crate::{
    capture::{self, Captures, Eyes, Reports},
    comeback::{Back, Place, Rescue},
    incoming::Incoming,
    jobs::{aside, Queue},
    mail::{Alarm, Inbox, Mail, Note},
    metrics::Metrics,
    net::{Arrived, Dial, Ear, Net, PictureIn, Sent, SoundIn},
    outside::{self, Board, Pc},
    picture::Card,
    sound::{self, Audio, Kit},
};

/// De quanto em quanto contar a altura das vozes.
const LEVELS_EVERY: Duration = Duration::from_millis(100);

/// De quanto em quanto medir o app, com Ajustes aberto.
const USAGE_EVERY: Duration = Duration::from_secs(2);

/// De quanto em quanto olhar os aparelhos de som, com Ajustes aberto.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// Plugar um aparelho gera vários avisos, e ele demora um pouco pra aparecer na lista.
const SETTLE: Duration = Duration::from_millis(500);

/// Com avisos sem parar, não espera mais que isto.
const SETTLE_MOST: Duration = Duration::from_secs(2);

/// O que cada parte do fechamento pode levar, e o total.
const LEAVE: Duration = Duration::from_secs(3);
const GOODBYE: Duration = Duration::from_secs(5);

/// Depois de cada mudança, as telas acertam o que é delas. Umas pedem outra volta.
const SYNCS: usize = 8;

/// Um arquivo preso por um antivírus costuma soltar logo.
const SAVE_TRIES: u32 = 3;

/// Tudo que muda entre o programa de verdade e os testes.
pub struct Setup {
    pub version: &'static str,
    pub data_dir: PathBuf,
    pub store: Store,
    pub loaded: Loaded,
    pub dial: Dial,
    pub kit: Kit,
    pub eyes: Arc<dyn Eyes>,
    pub graphics: Arc<Graphics>,
    pub engine: Engine,
    pub pc: Arc<dyn Pc>,
    pub updater: Result<Arc<Updater>, String>,
    /// O que já deu errado antes de as regras existirem.
    pub problems: Vec<ProblemId>,
    /// Este abriu no lugar de um que caiu.
    pub back: Option<Back>,
}

/// O que só a janela sabe fazer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Show,
    Close,
}

pub struct Program {
    pub app: App,
    pub ui: Ui,
    /// Pra janela, na ordem.
    pub orders: Vec<Order>,
    tasks: Vec<Task<Message>>,
    hands: Option<Hands>,
    mail: Mail,
    inbox: Inbox,
    alarm: Alarm,
    born: Instant,
    shown: bool,
    /// O seu id, pra quem mede as vozes.
    me: Arc<Mutex<String>>,
    back: Option<Place>,
    rescue: Arc<Rescue>,
    /// Os ajustes que o disco já tem, ou vai ter.
    on_disk: jambo_app::settings::Saved,
}

/// Quem faz o trabalho. Some ao fechar.
struct Hands {
    pc: Arc<dyn Pc>,
    kit: Kit,
    eyes: Arc<dyn Eyes>,
    graphics: Arc<Graphics>,
    logs: PathBuf,
    updater: Result<Arc<Updater>, String>,
    found: Arc<Mutex<Option<Found>>>,
    installer: Arc<Mutex<Option<Installer>>>,
    store: Arc<Mutex<Store>>,
    metrics: Arc<Mutex<Metrics>>,
    board: Arc<Mutex<Option<Box<dyn Board>>>>,
    usage: Option<tokio::task::JoinHandle<()>>,
    /// Com Ajustes aberto, olha os aparelhos de tempo em tempo.
    looking: Option<tokio::task::JoinHandle<()>>,
    /// A última lista mandada: sem ninguém pedir, só vai se mudou.
    listed: Arc<Mutex<Listed>>,
    look: Arc<Mutex<Look>>,
    // A ordem de soltar: as filas primeiro, com o que falta delas, e a rede por último.
    captures: Captures,
    keys: Queue,
    lists: Queue,
    photos: Queue,
    disk: Queue,
    incoming: Arc<Incoming>,
    audio: Arc<Audio>,
    net: Net,
    runtime: tokio::runtime::Runtime,
}

/// A próxima olhada nos aparelhos. Os pedidos que chegam antes dela viram um só: um cabo com mau
/// contato gera dezenas.
#[derive(Default)]
struct Look {
    /// Já está na fila.
    queued: bool,
    /// Alguém espera a resposta, mesmo igual à de antes.
    asked: bool,
    cams: bool,
    /// Plugaram algo: antes disto ele pode não aparecer na lista.
    settled: Option<Instant>,
}

/// Quem recebe o que a rede traz.
struct Ears {
    incoming: Arc<Incoming>,
    reports: Reports,
}

impl Ear for Ears {
    fn sound(&self, packet: SoundIn) {
        self.incoming.sound(packet);
    }

    fn picture(&self, frame: PictureIn) {
        self.incoming.picture(frame);
    }

    fn sending(&self, who: &str, sending: jambo_app::Sending) {
        self.incoming.sending(who, sending);
    }

    fn down(&self, who: &str) {
        self.incoming.down(who);
    }

    fn gone(&self, who: &str) {
        self.incoming.gone(who);
    }

    fn needs_key(&self, kind: Video, lane: jambo_video::Lane) {
        self.reports.needs_key(kind, lane);
    }

    fn arrived(&self, who: &str) -> Arrived {
        self.incoming.arrived(who)
    }

    fn sent(&self) -> Vec<Sent> {
        self.reports.sent()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn save(store: &Mutex<Store>, saved: &jambo_app::settings::Saved) -> Result<(), String> {
    let mut tries = 1;
    loop {
        match lock(store).save(saved) {
            Ok(()) => return Ok(()),
            Err(err) if tries < SAVE_TRIES => {
                tracing::warn!("não gravei os ajustes, tentando de novo: {err}");
                tries += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(err) => return Err(err.to_string()),
        }
    }
}

impl Program {
    /// Liga tudo e já executa os primeiros pedidos das regras. Só falha se o Windows não der
    /// nem as threads.
    pub fn start(setup: Setup, mail: Mail, inbox: Inbox) -> Result<Self, String> {
        let born = Instant::now();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .thread_name("rede")
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let logs = jambo_pc::logs::dir(&setup.data_dir);
        let net = Net::new(runtime.handle(), setup.data_dir, setup.dial, mail.clone());
        let audio = Arc::new(Audio::start(setup.kit.clone(), net.clone(), mail.clone())?);
        let card = Card::new(mail.clone());
        let incoming = Arc::new(Incoming::new(
            audio.sound().clone(),
            net.clone(),
            mail.clone(),
            setup.graphics.clone(),
            setup.engine,
            card.clone(),
        ));
        let captures = Captures::start(capture::Parts {
            eyes: setup.eyes.clone(),
            graphics: setup.graphics.clone(),
            engine: setup.engine,
            sound: audio.sound().clone(),
            net: net.clone(),
            mail: mail.clone(),
            card,
        })?;
        audio.on_screen_silenced(captures.silencer());
        net.connect(Arc::new(Ears {
            incoming: incoming.clone(),
            reports: captures.reports(),
        }));
        let me = Arc::new(Mutex::new(String::new()));
        runtime.spawn(levels(
            Arc::downgrade(&audio),
            Arc::downgrade(&incoming),
            me.clone(),
            mail.clone(),
        ));

        let store = Arc::new(Mutex::new(setup.store));
        let history = setup.back.as_ref().map(|back| back.history.clone());
        let rescue = {
            let (store, net) = (store.clone(), net.clone());
            let (voice, stop) = (Arc::downgrade(&audio), captures.stopper());
            Arc::new(Rescue::new(
                history.unwrap_or_default(),
                move |saved| {
                    if let Err(err) = save(&store, saved) {
                        tracing::error!("não gravei os ajustes: {err}");
                    }
                },
                move || net.close(Duration::from_millis(1_500)),
                move || {
                    if let Some(audio) = voice.upgrade() {
                        audio.shut();
                    }
                    stop();
                },
            ))
        };

        let on_disk = setup.loaded.saved.clone();
        let (app, first) = App::new(setup.loaded, setup.version, Duration::ZERO);
        let hands = Hands {
            pc: setup.pc,
            kit: setup.kit,
            eyes: setup.eyes,
            graphics: setup.graphics,
            metrics: Arc::new(Mutex::new(Metrics::new(&logs))),
            logs,
            updater: setup.updater,
            found: Arc::default(),
            installer: Arc::default(),
            store,
            board: Arc::default(),
            usage: None,
            looking: None,
            listed: Arc::default(),
            look: Arc::default(),
            captures,
            keys: Queue::start("teclas")?,
            lists: Queue::start("aparelhos")?,
            photos: Queue::start("fotos")?,
            disk: Queue::start("disco")?,
            incoming,
            audio,
            net,
            runtime,
        };
        let mut ui = Ui::new();
        let mut tasks = vec![ui.boot()];
        tasks.reserve(8);
        let mut program = Self {
            app,
            ui,
            orders: Vec::new(),
            tasks,
            hands: Some(hands),
            alarm: Alarm::start(mail.clone())?,
            mail,
            inbox,
            born,
            shown: true,
            me,
            back: setup.back.as_ref().map(|back| back.place.clone()),
            rescue,
            on_disk,
        };
        program.run(first);
        // A primeira vez é por nossa conta: `StartNode` só vem pra ligar de novo.
        if let Some(hands) = &program.hands {
            hands.net.start();
        }
        if let Some(back) = &setup.back {
            program.happened(Event::Problem(back.notice()));
        }
        for problem in setup.problems {
            program.happened(Event::Problem(problem));
        }
        program.settle();
        Ok(program)
    }

    /// Quem cuida do app se ele cair.
    pub fn rescue(&self) -> Arc<Rescue> {
        self.rescue.clone()
    }

    /// Já está se despedindo: a janela pode sumir.
    pub fn is_closing(&self) -> bool {
        self.hands.is_none()
    }

    /// Some sem se despedir de ninguém, como um PC que desliga. Só pros testes.
    #[doc(hidden)]
    pub fn vanish(mut self) {
        self.rescue.stand_down();
        if let Some(hands) = self.hands.take() {
            hands.runtime.shutdown_background();
        }
    }

    #[cfg(test)]
    pub(crate) fn inbox(&self) -> &Inbox {
        &self.inbox
    }

    #[cfg(test)]
    pub(crate) fn incoming(&self) -> Option<Arc<Incoming>> {
        self.hands.as_ref().map(|hands| hands.incoming.clone())
    }

    #[cfg(test)]
    pub(crate) fn store(&self) -> Option<Arc<Mutex<Store>>> {
        self.hands.as_ref().map(|hands| hands.store.clone())
    }

    #[cfg(test)]
    pub(crate) fn use_store(&self, store: Store) {
        if let Some(hands) = &self.hands {
            *lock(&hands.store) = store;
        }
    }

    fn now(&self) -> Duration {
        self.born.elapsed()
    }

    /// Uma mensagem das telas.
    pub fn send(&mut self, message: Message) {
        let output = self.ui.update(message, &self.app);
        self.apply(output);
        self.settle();
    }

    /// O que as outras threads mandaram.
    pub fn collect(&mut self) {
        self.inbox.open();
        while let Some(note) = self.inbox.next() {
            self.take_note(note);
        }
        self.settle();
    }

    pub(crate) fn take_note(&mut self, note: Note) {
        match note {
            Note::Event(event) => self.happened(event),
            Note::Answer(answer) => {
                let output = self.ui.update(Message::Answer(answer), &self.app);
                self.apply(output);
            }
            Note::Tick => {
                let effects = self.app.tick(self.now());
                self.run(effects);
            }
            Note::Show => self.orders.push(Order::Show),
            Note::Quit => self.act(Action::Quit),
            Note::Closed => self.orders.push(Order::Close),
            Note::Shown(shown) => self.set_shown(shown),
            Note::Devices { cams } => {
                if let Some(hands) = &self.hands {
                    hands.list_devices(&self.mail, Some(cams));
                }
            }
            Note::Calm(calm) => self.ui.set_reduce_motion(calm),
        }
    }

    pub fn act(&mut self, action: Action) {
        // Depois do `Quit` não há mais quem faça nada.
        if self.hands.is_some() {
            let effects = self.app.act(action, self.now());
            self.run(effects);
        }
    }

    /// A janela abriu. Só agora a placa de vídeo pode abrir pro resto do app.
    pub fn window_ready(&self) {
        if let Some(hands) = &self.hands {
            hands.graphics.window_ready();
        }
    }

    /// A janela apareceu, foi pra bandeja ou foi minimizada. Escondida, nada é desenhado.
    pub fn set_shown(&mut self, shown: bool) {
        if std::mem::replace(&mut self.shown, shown) == shown {
            return;
        }
        self.ui.set_shown(shown);
        if let Some(hands) = &self.hands {
            hands.captures.set_shown(shown);
        }
        self.happened(Event::WindowShown(shown));
        self.settle();
    }

    /// O que as telas pediram pro iced desde a última vez.
    pub fn take_tasks(&mut self) -> Task<Message> {
        Task::batch(self.tasks.drain(..))
    }

    fn happened(&mut self, event: Event) {
        if self.hands.is_none() {
            return;
        }
        let ready = matches!(event, Event::NodeReady { .. });
        let effects = self.app.on(event, self.now());
        self.run(effects);
        if let Some(place) = self.back.take_if(|_| ready) {
            self.come_back(place);
        }
    }

    /// De volta ao canal, como a pessoa estava. Cala antes de entrar.
    fn come_back(&mut self, place: Place) {
        // O mudo antes: ensurdecido, o mesmo botão faria voltar a ouvir.
        if place.muted != self.app.call.mic.muted() {
            self.act(Action::ToggleMute);
        }
        if place.deafened != self.app.call.deafened {
            self.act(Action::ToggleDeafen);
        }
        // Fora do canal, o mudo vale pra quando a pessoa entrar.
        if let Some(channel) = place.channel {
            self.act(Action::Join(channel));
        }
    }

    fn apply(&mut self, output: Output) {
        self.tasks.extend(output.task);
        for action in output.actions {
            self.act(action);
        }
        for ask in output.asks {
            self.answer(ask);
        }
    }

    fn run(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            self.exec(effect);
        }
    }

    /// Depois de qualquer mudança: as telas se acertam, o despertador pega a próxima hora, e o
    /// resgate fica sabendo de tudo.
    fn settle(&mut self) {
        for _ in 0..SYNCS {
            let output = self.ui.sync(&self.app);
            let quiet = output.actions.is_empty() && output.asks.is_empty();
            self.apply(output);
            if quiet {
                break;
            }
        }
        self.alarm
            .set(self.app.next_wake().map(|at| self.born + at));
        if *lock(&self.me) != self.app.profile.id {
            lock(&self.me).clone_from(&self.app.profile.id);
        }
        if let Some(hands) = &mut self.hands {
            hands.keep_looking(&self.mail, self.app.panel.open);
        }
        let call = &self.app.call;
        let hidden = !self.shown;
        let place = match &self.back {
            // A rede ainda não ligou, e ninguém voltou pro lugar: caindo de novo, é o mesmo.
            Some(back) => Place {
                hidden,
                ..back.clone()
            },
            None => Place {
                channel: call.channel.as_ref().or(call.joining.as_ref()).cloned(),
                // O seu mudo, e não o de quem ensurdeceu: voltar a ouvir não pode abrir a voz.
                muted: call.mic.muted(),
                deafened: call.deafened,
                hidden,
            },
        };
        let unsaved = (*self.app.saved() != self.on_disk).then(|| self.app.saved().clone());
        self.rescue.note(place, unsaved, &self.app.profile.codes());
    }

    // Os três abaixo não têm `_ =>`: um caso novo no `jambo-app` ou no `jambo-ui` para a
    // compilação aqui.

    pub(crate) fn exec(&mut self, effect: Effect) {
        let Some(hands) = &mut self.hands else {
            return;
        };
        let (mail, me) = (&self.mail, &self.app.profile.id);
        match effect {
            Effect::Node { ticket, cmd } => hands.net.node(ticket, cmd),
            Effect::StartNode => hands.net.start(),

            Effect::Reconnect(id) => hands.net.reconnect(&id),
            Effect::Tell { to, state } => {
                // Quem vai receber fica pronto antes de o pedido sair.
                for (kind, on) in [
                    (Video::Cam, state.wants_cam),
                    (Video::Screen, state.wants_screen),
                ] {
                    let slot = on.then(|| self.ui.slot(&to, kind));
                    hands.incoming.want(&to, kind, slot);
                }
                hands.net.tell(&to, &state);
            }
            Effect::Toss(hit) => hands.net.toss(&hit),
            Effect::Send { to, sends } => hands.net.send(&to, sends),

            Effect::OpenMic { ask, device } => hands.audio.open_mic(device, ask),
            Effect::CloseMic { ask } => hands.audio.close_mic(ask),
            Effect::TuneMic(tune) => hands.audio.tune_mic(tune),
            Effect::Transmit(on) => hands.audio.transmit(on),
            Effect::ResumeMic => hands.audio.resume_mic(),
            Effect::OpenMicTest {
                ticket,
                device,
                tune,
            } => hands.audio.open_test(ticket, device, tune),
            Effect::TuneMicTest { ticket, tune } => hands.audio.tune_test(ticket, tune),
            Effect::CloseMicTest(ticket) => hands.audio.close_test(ticket),
            Effect::OpenSpeaker { ask, device } => hands.audio.open_speaker(device, ask),
            Effect::CloseSpeaker { ask } => hands.audio.close_speaker(ask),
            Effect::Silence(on) => hands.audio.silence(on),
            Effect::Gain { id, of, gain } => hands.incoming.gain(&id, of, gain),
            Effect::Clean { id, on } => hands.incoming.clean(&id, on),
            Effect::ChosenSounds {
                mine,
                enter,
                leave,
                on,
            } => {
                let opening = hands.audio.chosen_sounds(mine, enter, leave, on);
                hands.photos.run(opening);
            }
            Effect::Play {
                ticket,
                sound,
                speaker,
                volume,
            } => hands.audio.play(ticket, sound, speaker, volume),

            // A qualidade vem logo depois, no `Encode`.
            Effect::OpenCam {
                ticket,
                device,
                preset: _,
            } => {
                let slot = self.ui.slot(me, Video::Cam);
                hands.captures.open_camera(ticket, device, slot);
            }
            Effect::ListScreens => hands.captures.list(),
            Effect::OpenScreen {
                ticket,
                source,
                sound,
                preset: _,
            } => {
                let slot = self.ui.slot(me, Video::Screen);
                hands.captures.open_screen(ticket, source, sound, slot);
            }
            Effect::CloseCapture(ticket) => hands.captures.close(ticket),
            Effect::Encode {
                ticket,
                kind: _,
                good,
                light,
            } => hands.captures.encode(ticket, good, light),

            Effect::HoldKey { ticket, key } => hands.hold_key(mail, ticket, key),
            Effect::ReleaseKey(ticket) => hands.release_key(mail, ticket),
            Effect::CheckKey => hands.check_key(mail),

            Effect::SaveSettings(saved) => {
                self.on_disk.clone_from(&saved);
                let (store, mail) = (hands.store.clone(), mail.clone());
                hands
                    .disk
                    .run(move || mail.event(Event::SettingsSaved(save(&store, &saved))));
            }
            Effect::ListDevices => hands.list_devices(mail, None),
            Effect::CheckUpdate => hands.check_update(mail),
            Effect::DownloadUpdate => hands.download_update(mail),
            Effect::InstallUpdate => hands.install_update(mail),
            Effect::OpenLogs => {
                let (pc, logs) = (hands.pc.clone(), hands.logs.clone());
                or_problem(mail, "logs", ProblemId::LogsFolder, move || {
                    pc.open_logs(&logs)
                });
            }
            Effect::OpenWindows(page) => {
                let pc = hands.pc.clone();
                or_problem(
                    mail,
                    "configuracoes",
                    ProblemId::WindowsSettings,
                    move || pc.open_page(page),
                );
            }
            Effect::Export(text) => {
                let codes = self.app.profile.codes();
                let codes = codes.into_iter().map(str::to_owned).collect();
                hands.export(mail, self.app.version.clone(), text, codes);
            }
            Effect::LogCall(moment, state) => {
                let (metrics, mut rows) = (hands.metrics.clone(), hands.net.rows());
                for row in &mut rows {
                    // As regras sabem também o que segura cada vídeo.
                    let link = self.app.call.links.get(&row.id);
                    if let Some(link) = link.filter(|link| link.is_up() && row.state.is_up()) {
                        row.numbers.clone_from(&link.numbers);
                    }
                }
                let (me, talks) = (self.app.profile.id.clone(), self.app.call.talks.clone());
                hands
                    .disk
                    .run(move || lock(&metrics).write(moment, state, &rows, &me, &talks));
            }
            effect @ (Effect::ShowJambo { .. } | Effect::ClearJambos) => {
                self.ui.effect(&effect);
            }
            Effect::Quit => self.say_goodbye(),
        }
    }

    pub(crate) fn answer(&mut self, ask: Ask) {
        let Some(hands) = &mut self.hands else {
            return;
        };
        let mail = self.mail.clone();
        match ask {
            Ask::PickPhoto => {
                let (pc, to) = (hands.pc.clone(), mail.clone());
                let started = aside("escolher-foto", move || {
                    to.send(Note::Answer(match pc.pick_photo() {
                        Ok(picked) => Answer::Picked(Ok(picked)),
                        Err(why) => Answer::PhotoFailed(why),
                    }));
                });
                if let Err(err) = started {
                    mail.send(Note::Answer(Answer::Picked(Err(err))));
                }
            }
            Ask::PickBanner => {
                let (pc, to) = (hands.pc.clone(), mail.clone());
                let started = aside("escolher-banner", move || {
                    to.send(Note::Answer(match pc.pick_banner() {
                        Ok(picked) => Answer::PickedBanner(Ok(picked)),
                        Err(why) => Answer::PhotoFailed(why),
                    }));
                });
                if let Err(err) = started {
                    mail.send(Note::Answer(Answer::PickedBanner(Err(err))));
                }
            }
            Ask::PickSound(whose, which) => {
                let (pc, to) = (hands.pc.clone(), mail.clone());
                let started = aside("escolher-som", move || {
                    to.send(Note::Answer(Answer::PickedSound(
                        whose,
                        which,
                        pc.pick_sound(),
                    )));
                });
                if let Err(err) = started {
                    tracing::warn!("não abri a escolha do som: {err}");
                    let failed = Answer::PickedSound(whose, which, Err(SoundTrouble::Failed));
                    mail.send(Note::Answer(failed));
                }
            }
            Ask::OpenMotion(motion) => hands.photos.run(move || {
                let moving = outside::open_motion(&motion);
                mail.send(Note::Answer(Answer::Moving(motion, moving)));
            }),
            Ask::OpenBanner(url) => hands.photos.run(move || {
                let photo = outside::open_banner(&url);
                mail.send(Note::Answer(Answer::Opened(url, photo)));
            }),
            Ask::OpenPhoto(url) => hands.photos.run(move || {
                let photo = outside::open_photo(&url);
                mail.send(Note::Answer(Answer::Opened(url, photo)));
            }),
            Ask::Copy(text) => {
                let (pc, to) = (hands.pc.clone(), mail.clone());
                let started = aside("copiar", move || {
                    let copied = pc.copy(&text);
                    if let Err(err) = &copied {
                        tracing::warn!("não consegui copiar: {err}");
                    }
                    to.send(Note::Answer(Answer::Copied(copied.is_ok())));
                });
                if started.is_err() {
                    mail.send(Note::Answer(Answer::Copied(false)));
                }
            }
            Ask::Random => mail.send(Note::Answer(Answer::Random(outside::random()))),
            Ask::Usage(on) => {
                if let Some(old) = hands.usage.take() {
                    old.abort();
                }
                hands.usage = on.then(|| hands.runtime.spawn(measure(mail)));
            }
            Ask::Report(problem) => self.happened(Event::Problem(problem)),
        }
    }

    /// Grava, sai do grupo, solta tudo e só então deixa a janela fechar.
    fn say_goodbye(&mut self) {
        let Some(hands) = self.hands.take() else {
            return;
        };
        tracing::info!("Jambo Talk fechando");
        self.rescue.stand_down();
        let (mail, late) = (self.mail.clone(), self.mail.clone());
        let (done, wait) = std::sync::mpsc::channel::<()>();
        // O prazo vale mesmo com um aparelho preso: o Windows não espera pra sempre.
        let watched = aside("prazo-de-fechar", move || {
            if wait.recv_timeout(GOODBYE).is_err() {
                tracing::warn!("fechando sem esperar o que falta");
            }
            late.send(Note::Closed);
        });
        let ended = aside("despedida", move || {
            hands.close();
            let _ = done.send(());
        });
        if watched.is_err() || ended.is_err() {
            mail.send(Note::Closed);
        }
    }
}

impl Drop for Program {
    /// A janela acabou sem passar pelo `Quit`: despede do mesmo jeito, e espera.
    fn drop(&mut self) {
        if self.hands.is_none() {
            return;
        }
        self.act(Action::Quit);
        let until = Instant::now() + GOODBYE + Duration::from_secs(1);
        while !self.mail.is_closed() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Faz algo que só importa se falhar.
fn or_problem(
    mail: &Mail,
    name: &str,
    problem: ProblemId,
    job: impl FnOnce() -> Result<(), String> + Send + 'static,
) {
    let to = mail.clone();
    let started = aside(name, move || {
        if let Err(err) = job() {
            tracing::warn!("{problem:?}: {err}");
            to.event(Event::Problem(problem));
        }
    });
    if started.is_err() {
        mail.event(Event::Problem(problem));
    }
}

impl Hands {
    fn hold_key(&self, mail: &Mail, ticket: Ticket, key: String) {
        let (pc, board, mail) = (self.pc.clone(), self.board.clone(), mail.clone());
        self.keys.run(move || {
            let mut board = lock(&board);
            let result = match &*board {
                Some(board) => board.hold(&key),
                None => {
                    let to = mail.clone();
                    let heard = Box::new(move |down| to.event(Event::Key { down }));
                    pc.board(heard)
                        .and_then(|started| board.insert(started).hold(&key))
                }
            };
            mail.event(Event::KeyHeld { ticket, result });
        });
    }

    fn release_key(&self, mail: &Mail, ticket: Ticket) {
        let (board, mail) = (self.board.clone(), mail.clone());
        self.keys.run(move || {
            let result = lock(&board)
                .as_ref()
                .map_or(Ok(()), |board| board.release());
            mail.event(Event::KeyReleased { ticket, result });
        });
    }

    fn check_key(&self, mail: &Mail) {
        let (board, mail) = (self.board.clone(), mail.clone());
        self.keys.run(move || match &*lock(&board) {
            Some(board) => board.check(),
            // Nenhuma tecla com o app: não há o que estar apertado.
            None => mail.event(Event::Key { down: false }),
        });
    }

    fn keep_looking(&mut self, mail: &Mail, on: bool) {
        if !on {
            if let Some(looking) = self.looking.take() {
                looking.abort();
            }
        } else if self.looking.is_none() {
            self.looking = Some(self.runtime.spawn(look(mail.clone())));
        }
    }

    /// `unasked` é uma olhada sem ninguém pedir, com ou sem as câmeras.
    fn list_devices(&self, mail: &Mail, unasked: Option<bool>) {
        let mut next = lock(&self.look);
        next.asked |= unasked.is_none();
        next.cams |= unasked != Some(false);
        if unasked == Some(true) {
            next.settled = Some(Instant::now() + SETTLE);
        }
        if std::mem::replace(&mut next.queued, true) {
            return;
        }
        drop(next);
        let (kit, eyes, mail) = (self.kit.clone(), self.eyes.clone(), mail.clone());
        let (last, look) = (self.listed.clone(), self.look.clone());
        self.lists.run(move || {
            let most = Instant::now() + SETTLE_MOST;
            // O que chegar depois daqui já é outra olhada.
            let wanted = loop {
                let mut next = lock(&look);
                let now = Instant::now();
                match next.settled.map(|at| at.min(most)) {
                    Some(at) if at > now => {
                        drop(next);
                        std::thread::sleep(at - now);
                    }
                    _ => break std::mem::take(&mut *next),
                }
            };
            let cams = match wanted.cams {
                false => lock(&last).cams.clone(),
                true => eyes
                    .cameras()
                    .map_err(|err| tracing::warn!("não consegui listar as câmeras: {err}"))
                    .ok(),
            };
            let now = Listed {
                mics: sound::list(&*kit.devices, Direction::Input),
                cams,
                speakers: sound::list(&*kit.devices, Direction::Output),
            };
            let before = std::mem::replace(&mut *lock(&last), now.clone());
            if wanted.asked || before != now {
                mail.event(Event::Devices(now));
            }
        });
    }

    fn check_update(&self, mail: &Mail) {
        let (updater, found, mail) = (self.updater.clone(), self.found.clone(), mail.clone());
        self.runtime.spawn(async move {
            let result = match updater {
                Ok(updater) => updater.check().await.map_err(|e| e.to_string()),
                Err(err) => Err(err),
            };
            let result = result.map(|(published, new)| {
                mail.event(Event::UpdatePublished(published.to_string()));
                let version = new.as_ref().map(|new| new.version.to_string());
                *lock(&found) = new;
                version
            });
            mail.event(Event::UpdateFound(result));
        });
    }

    fn download_update(&self, mail: &Mail) {
        let (updater, mail) = (self.updater.clone(), mail.clone());
        let (found, installer) = (self.found.clone(), self.installer.clone());
        self.runtime.spawn(async move {
            let new = lock(&found).clone();
            let result = match (updater, new) {
                (Ok(updater), Some(new)) => {
                    let told = mail.clone();
                    let mut before = 0;
                    let progress = move |part: f32| {
                        // De 1 em 1%: cada aviso refaz a tela.
                        let now = (part * 100.0) as u32;
                        if std::mem::replace(&mut before, now) != now {
                            told.event(Event::UpdateProgress(part));
                        }
                    };
                    let result = updater.download(&new, progress).await;
                    result.map_err(|e| e.to_string())
                }
                (Err(err), _) => Err(err),
                (Ok(_), None) => Err("não há versão nova pra baixar".into()),
            };
            let result = result.map(|new| *lock(&installer) = Some(new));
            mail.event(Event::UpdateDownloaded(result));
        });
    }

    /// Na fila do disco: os ajustes que as regras mandaram gravar antes já foram.
    fn install_update(&self, mail: &Mail) {
        let (installer, mail) = (self.installer.clone(), mail.clone());
        self.disk.run(move || {
            let result = match &*lock(&installer) {
                Some(new) => new.run().map_err(|e| e.to_string()),
                None => Err("a versão nova não foi baixada".into()),
            };
            match result {
                // O instalador espera uns segundos o app sair do grupo e fechar sozinho.
                Ok(()) => mail.send(Note::Quit),
                Err(err) => mail.event(Event::InstallFailed(err)),
            }
        });
    }

    fn export(&self, mail: &Mail, version: String, text: String, codes: Vec<String>) {
        let (pc, logs, graphics) = (self.pc.clone(), self.logs.clone(), self.graphics.clone());
        let to = mail.clone();
        let started = aside("diagnostico", move || {
            let card = match graphics.current() {
                Ok(gpu) => gpu.name().to_owned(),
                Err(err) => format!("não respondeu ({err})"),
            };
            let summary = outside::describe(&version, &card, &text);
            let secrets: Vec<_> = codes.iter().map(String::as_str).collect();
            to.event(Event::Exported(pc.export(&logs, &summary, &secrets)));
        });
        if let Err(err) = started {
            mail.event(Event::Exported(Err(err)));
        }
    }

    fn close(mut self) {
        if let Some(usage) = self.usage.take() {
            usage.abort();
        }
        if let Some(looking) = self.looking.take() {
            looking.abort();
        }
        // Soltar uma fila espera o que falta nela: os ajustes já pedidos vão pro disco. Em outra
        // thread, porque um disco preso não pode impedir o grupo de saber.
        let (disk, (saving, saved)) = (self.disk, std::sync::mpsc::channel::<()>());
        let _ = aside("gravar-e-sair", move || {
            drop(disk);
            drop(saving);
        });
        self.net.close(LEAVE);
        let _ = saved.recv();
        // Listar os aparelhos não muda mais nada, e o Windows pode prender.
        self.lists.leave();
        drop((self.captures, self.keys, self.board));
        drop((self.incoming, self.audio));
        self.runtime.shutdown_background();
    }
}

/// Enquanto há chamada, conta a altura de cada voz. A sua é a do microfone já limpo.
async fn levels(
    audio: std::sync::Weak<Audio>,
    incoming: std::sync::Weak<Incoming>,
    me: Arc<Mutex<String>>,
    mail: Mail,
) {
    let mut clock = tokio::time::interval(LEVELS_EVERY);
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        clock.tick().await;
        let (Some(audio), Some(incoming)) = (audio.upgrade(), incoming.upgrade()) else {
            return;
        };
        if audio.is_on() {
            let mut levels = incoming.levels();
            levels.push((lock(&me).clone(), audio.level()));
            mail.event(Event::Levels(levels));
        }
    }
}

/// Um fone no plugue comum não gera aviso do Windows: com Ajustes aberto, olha sempre.
async fn look(mail: Mail) {
    loop {
        tokio::time::sleep(LOOK_EVERY).await;
        mail.send(Note::Devices { cams: false });
    }
}

async fn measure(mail: Mail) {
    let mut meter = Meter::default();
    loop {
        let now = meter.look();
        mail.send(Note::Answer(Answer::Usage(Usage {
            cpu: now.cpu.map(|cpu| cpu as f32),
            memory_mb: u32::try_from(now.memory_mb).unwrap_or(u32::MAX),
        })));
        tokio::time::sleep(USAGE_EVERY).await;
    }
}
