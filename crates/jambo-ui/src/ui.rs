//! O que é só da tela: janelinha aberta, texto sendo digitado, menu, foto que chegou, jambo
//! voando. As regras são todas do `jambo-app`.
//!
//! O programa final chama, a cada mensagem: `Ui::update`, executa `Output::actions` no
//! `App`, atende `Output::asks` e, sempre que o `App` mudar por qualquer motivo, `Ui::sync`.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc,
    },
    time::{Duration, Instant},
};

use iced::{
    event,
    futures::{channel::mpsc, StreamExt},
    keyboard::{self, key::Named, Key},
    widget::operation,
    window, Event, Point, Size, Subscription, Task,
};
use iced_runtime::{task, window::Action as WindowAction};
use jambo_app::{
    problems::ProblemId, texts, tiles::TileKey, Action, App, Effect, PeerId, Screen, SoundOf,
    Video, View, Whose,
};
use jambo_core::{
    config::{MAX_GROUP_CODE_CHARS, MIN_GROUP_CODE_CHARS},
    sounds::Which,
    Blob, MemberView,
};

use crate::{
    draft::{Change, GroupStep, OtherStep, Settings, Tab},
    gpu::{self, sprites::Photo, video::VideoSlot, Wake},
    jambos::{self, Jambos},
    widgets::{basket::Hand, focus, spot::Places, Moving},
};

#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Vai pro `App::act`.
    Act(Action),
    /// Só mexe na tela.
    Local(Local),
    /// A resposta do programa a um `Ask`.
    Answer(Answer),
}

impl From<Action> for Message {
    fn from(action: Action) -> Self {
        Self::Act(action)
    }
}

impl From<Local> for Message {
    fn from(local: Local) -> Self {
        Self::Local(local)
    }
}

/// O que a tela precisa do Windows, e o programa final faz.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// Abre a janela de escolher uma imagem. Responde `Answer::Picked`.
    PickPhoto,
    /// Abre e reduz esta foto (`MemberView::avatar`). Responde `Answer::Opened`.
    OpenPhoto(String),
    /// Abre a janela de escolher uma imagem pro banner. Responde `Answer::PickedBanner`.
    PickBanner,
    /// Abre este banner (`MemberView::banner`). Responde `Answer::Opened`.
    OpenBanner(String),
    /// Abre os quadros de uma foto que se mexe (`MemberView::motion`). Responde
    /// `Answer::Moving`.
    OpenMotion(Blob),
    /// Abre a janela de escolher um som de entrada ou saída. Responde `Answer::PickedSound`.
    PickSound(Whose, Which),
    /// Copia o texto. Responde `Answer::Copied`.
    Copy(String),
    /// Sorteia o código de um grupo novo. Responde `Answer::Random`.
    Random,
    /// Mede quanto o app usa deste PC a cada 2 s e manda `Answer::Usage`, até vir `false`.
    Usage(bool),
    /// Passa adiante pro `App`, como `Event::Problem`.
    Report(ProblemId),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// `Ok(None)`: a pessoa desistiu. A foto vem pronta pro `Action`, e em pixels.
    ///
    /// `Err` é pro que não coube em [`Answer::PhotoFailed`]: o texto só vai pro registro.
    ///
    /// O último são os quadros, se a foto se mexe.
    Picked(Result<Option<(String, Photo, Option<Blob>)>, String>),
    /// O mesmo, de `Ask::PickBanner`.
    PickedBanner(Result<Option<(String, Photo)>, String>),
    /// A resposta de `Ask::PickPhoto` ou `Ask::PickBanner` quando se sabe por que não deu.
    PhotoFailed(PhotoTrouble),
    /// Uma foto de até 256 x 256 ou um banner de até 1024 x 1024, ou `None` se não deu pra abrir: fica a inicial.
    Opened(String, Option<Photo>),
    /// `None` se não deu pra abrir: a foto fica parada.
    Moving(Blob, Option<Moving>),
    /// O som já cortado e compactado. `Ok(None)`: a pessoa desistiu.
    PickedSound(Whose, Which, Result<Option<Blob>, SoundTrouble>),
    Copied(bool),
    /// Bytes sorteados pelo Windows, ou `None` se ele não conseguiu.
    Random(Option<[u8; 16]>),
    Usage(Usage),
    /// A miniatura de uma das telas ou janelas da escolha. Não é obrigatória.
    Thumb(u64, Photo),
}

/// Por que a foto escolhida não veio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotoTrouble {
    /// A janela de escolher, que é do Windows, não abriu.
    Window,
    NotAnImage,
    TooBig,
    /// O arquivo está lá, mas não deu pra ler.
    Unreadable,
}

impl PhotoTrouble {
    fn text(self) -> &'static str {
        match self {
            Self::Window => "O Windows não abriu a janela de escolher imagem. Tente de novo. Se continuar, reinicie o PC.",
            Self::NotAnImage => "O Windows deste PC não sabe abrir esse arquivo. Acontece com fotos HEIC e AVIF, comuns em celular. Escolha uma em JPG ou PNG.",
            Self::TooBig => "Essa imagem é grande demais. Escolha uma menor, ou diminua ela antes.",
            Self::Unreadable => "O Windows não deixou ler esse arquivo. Ele pode estar na nuvem ou aberto em outro programa. Copie ele pra este PC e escolha de novo.",
        }
    }
}

/// Por que o som escolhido não serviu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundTrouble {
    /// A janela de escolher, que é do Windows, não abriu.
    Window,
    NotASound,
    Silent,
    /// O arquivo está lá, mas não deu pra ler.
    Unreadable,
    /// O som abriu, e o app não conseguiu compactar.
    Failed,
}

fn set_sound(whose: Whose, which: Which, data: Option<Blob>) -> Action {
    match whose {
        Whose::Group => Action::SetGroupSound { which, data },
        Whose::Mine => Action::SetMySound { which, data },
    }
}

impl SoundTrouble {
    fn text(self) -> &'static str {
        match self {
            Self::Window => "O Windows não abriu a janela de escolher o som. Tente de novo. Se continuar, reinicie o PC.",
            Self::NotASound => "O Windows deste PC não sabe abrir esse arquivo como som. Escolha um em MP3, WAV ou M4A.",
            Self::Silent => "Esse arquivo não tem som nenhum, é só silêncio. Escolha outro.",
            Self::Unreadable => "O Windows não deixou ler esse arquivo. Ele pode estar na nuvem ou aberto em outro programa. Copie ele pra este PC e escolha de novo.",
            Self::Failed => "O app não conseguiu preparar esse som. Tente de novo ou escolha outro, em MP3 ou WAV.",
        }
    }
}

/// Quanto o app usa deste PC.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Usage {
    /// Em %, ou `None` se ainda está medindo.
    pub cpu: Option<f32>,
    pub memory_mb: u32,
}

/// O que `Ui` pede de volta.
#[derive(Default)]
pub struct Output {
    /// Pro `App::act`, na ordem.
    pub actions: Vec<Action>,
    pub asks: Vec<Ask>,
    /// Pro próprio `iced`.
    pub task: Option<Task<Message>>,
}

impl Output {
    fn task(&mut self, task: Task<Message>) {
        self.task = Some(match self.task.take() {
            Some(before) => before.chain(task),
            None => task,
        });
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Local {
    /// Tab, ou Shift+Tab.
    Step {
        back: bool,
    },
    Escape,
    /// A janela perdeu o foco.
    Blur,
    /// Passou da hora de alguma coisa sumir.
    Alarm,
    /// A placa de vídeo recusou alguma coisa.
    Trouble,
    /// Chegou uma imagem maior do que a placa aceita.
    TooBig,
    Menu(Menu),
    /// Abre o volume de alguém. `at` é na medida da lista em que a pessoa está, e a tela
    /// acha onde fica na janela.
    VolumeOf {
        id: PeerId,
        name: String,
        of: SoundOf,
        at: Point,
    },
    CloseMenu,
    /// Uma opção do menu: fecha ele e faz isto.
    Chosen(Box<Message>),
    Open(Dialog),
    CloseDialog,
    /// Fecha Ajustes, se não houver mudança sem aplicar.
    CloseSettings,
    // Campos das janelinhas e da entrada.
    Name(String),
    Code(String),
    AskCode,
    CopyCode,
    PickPhoto,
    DropPhoto,
    PickBanner,
    DropBanner,
    /// Trocar um som, do grupo ou só deste PC, por um arquivo.
    PickSound(Whose, Which),
    /// Largar esse som: o do grupo volta ao do app, e o só deste PC, ao do grupo.
    DropSound(Whose, Which),
    Submit,
    AskDelete,
    Delete,
    ToggleNumbers,
    Retry(PeerId),
    // Ajustes.
    Tab(Tab),
    Change(Change),
    Record(bool),
    /// Apertou uma tecla que não dá pra segurar. Continua esperando outra.
    KeyRefused,
    Apply,
    ApplyAndClose,
    ShowCode(bool),
    Group(Option<GroupStep>),
    /// Um dos outros grupos, pelo código. `None` fecha o que estiver aberto.
    Other(Option<(String, OtherStep)>),
    /// Entra num dos outros grupos. No meio de uma chamada, confirma antes.
    EnterOther(String),
    ForgetOther(String),
    /// Sai de Ajustes e vai pra outra tela.
    Go(View),
    // Escolha do que compartilhar.
    Pick(u64),
    ShareSound(bool),
    Share(u64),
    Silence(PeerId),
    Leave,
    Hand(Hand),
}

/// O menu aberto. Só um por vez.
#[derive(Debug, Clone, PartialEq)]
pub enum Menu {
    CamQuality,
    ScreenQuality,
    /// Uma das listas de Ajustes.
    Select(Select),
    Volume {
        id: PeerId,
        name: String,
        of: SoundOf,
        at: Point,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Select {
    Mic,
    Speaker,
    Cam,
    CamQuality,
    ScreenQuality,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Dialog {
    Name(NameForm),
    /// O seu, pra mudar.
    Profile(Person),
    /// O de alguém do grupo, só pra ver.
    Member(PeerId),
    Links {
        numbers: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct NameForm {
    pub of: Naming,
    pub name: String,
    /// Já apertou "Apagar canal" uma vez.
    pub deleting: bool,
}

/// O que ganha o nome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Naming {
    NewChannel,
    Channel(String),
    Group,
}

/// Nome, foto e banner sendo mudados.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Person {
    pub name: String,
    pub avatar: Option<String>,
    /// Os quadros da foto, se ela se mexe.
    pub motion: Option<Blob>,
    /// A tela de entrada não mostra nem muda.
    pub banner: Option<String>,
    pub error: Option<&'static str>,
}

/// A tela de entrada.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Start {
    pub person: Person,
    pub code: String,
    /// O código foi criado agora, e ainda não foi mexido.
    pub created: bool,
    pub copied: bool,
}

impl Start {
    pub fn ready(&self) -> bool {
        !self.person.name.trim().is_empty() && code_ok(&self.code)
    }
}

pub fn code_ok(code: &str) -> bool {
    code.trim().chars().count() >= MIN_GROUP_CODE_CHARS
}

/// A escolha do que compartilhar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share {
    pub source: Option<u64>,
    pub sound: bool,
}

/// Por quanto tempo ainda pode chegar um quadro de um vídeo que acabou.
const LEFTOVER: Duration = Duration::from_secs(1);
const LOST_PHOTO: &str =
    "Não consegui abrir a sua foto, e no lugar dela fica a inicial. Clique nela e escolha outra.";
const NO_PHOTO: &str = "A foto escolhida não veio. Tente de novo ou escolha outra, em JPG ou PNG.";
const LOST_BANNER: &str =
    "Não consegui abrir o seu banner, e no lugar dele fica uma cor. Clique nele e escolha outro.";
const NO_BANNER: &str =
    "O banner escolhido não veio. Tente de novo ou escolha outra imagem, em JPG ou PNG.";
const NO_COPY: &str = "Não consegui copiar. Selecione o código e aperte Ctrl+C.";
const NO_RANDOM: &str = "O Windows não conseguiu sortear um código. Tente de novo.";
/// "Tentar de novo" fica apagado por esse tempo.
const RETRY: Duration = Duration::from_secs(3);
/// O som chega um instante depois da imagem: espera antes de dizer que não tem.
const NO_SOUND: Duration = Duration::from_secs(2);
/// Os nomes dos campos que ganham o foco ao abrir.
pub const NAME_FIELD: &str = "nome";
pub const CODE_FIELD: &str = "codigo";
pub const MAX_NAME: usize = 32;

/// Uma foto pedida.
#[derive(Debug, Clone, PartialEq)]
enum Shot {
    Opening,
    /// Não abriu: fica a inicial.
    Bad,
    Ready(Photo),
}

pub struct Ui {
    reduce_motion: bool,
    shown: Arc<AtomicBool>,
    wake: mpsc::Sender<Wake>,
    waker: Option<mpsc::Receiver<Wake>>,
    pub(crate) dialog: Option<Dialog>,
    pub(crate) settings: Option<Settings>,
    pub(crate) start: Option<Start>,
    pub(crate) share: Option<Share>,
    pub(crate) menu: Option<Menu>,
    pub(crate) jambos: Jambos,
    pub(crate) places: Places,
    pub(crate) usage: Option<Usage>,
    asked_usage: bool,
    retried: Option<(PeerId, Instant)>,
    photos: Vec<(String, Shot)>,
    /// As fotos que se mexem, de quem está por perto. `None` até abrir, ou se não abriu.
    moving: Vec<(Blob, Option<Moving>)>,
    thumbs: HashMap<u64, Photo>,
    slots: BTreeMap<(PeerId, Video), VideoSlot>,
    /// Quem está mandando vídeo, pelo que o grupo diz.
    sending: BTreeSet<(PeerId, Video)>,
    /// Os quadros com imagem, e desde quando.
    showing: BTreeMap<(PeerId, Video), Instant>,
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}

impl Ui {
    pub fn new() -> Self {
        let (wake, waker) = mpsc::channel(4);
        Self {
            reduce_motion: false,
            shown: Arc::new(AtomicBool::new(true)),
            wake,
            waker: Some(waker),
            dialog: None,
            settings: None,
            start: None,
            share: None,
            menu: None,
            jambos: Jambos::default(),
            places: Places::default(),
            usage: None,
            asked_usage: false,
            retried: None,
            photos: Vec::new(),
            moving: Vec::new(),
            thumbs: HashMap::new(),
            slots: BTreeMap::new(),
            sending: BTreeSet::new(),
            showing: BTreeMap::new(),
        }
    }

    /// Roda junto com a janela, uma vez só: é por onde os quadros de vídeo pedem pra ser
    /// desenhados.
    pub fn boot(&mut self) -> Task<Message> {
        let Some(waker) = self.waker.take() else {
            return Task::none();
        };
        gpu::listen(self.wake.clone());
        let shown = Arc::clone(&self.shown);
        // Só o redesenho, sem mensagem: a tela não é refeita a cada quadro.
        Task::stream(waker.map(Some)).then(move |wake| match wake {
            Some(Wake::Frame) if shown.load(Relaxed) => {
                task::effect(iced_runtime::Action::Window(WindowAction::RedrawAll))
            }
            Some(Wake::Trouble) => Task::done(Local::Trouble.into()),
            Some(Wake::TooBig) => Task::done(Local::TooBig.into()),
            _ => Task::none(),
        })
    }

    /// O "reduzir movimento" do Windows.
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.reduce_motion = on;
    }

    /// A janela apareceu ou sumiu (bandeja, minimizada). Escondida, nada se mexe.
    pub fn set_shown(&mut self, shown: bool) {
        self.shown.store(shown, Relaxed);
    }

    /// Nada se mexe sozinho.
    pub(crate) fn still(&self) -> bool {
        self.reduce_motion || !self.shown.load(Relaxed)
    }

    /// A caixa do vídeo de um quadro, pra entregar a quem descomprime. É sempre a mesma.
    pub fn slot(&mut self, id: &str, kind: Video) -> VideoSlot {
        let wake = &self.wake;
        let slot = self.slots.entry((id.to_owned(), kind));
        let slot = slot.or_insert_with(|| VideoSlot::new(wake.clone()));
        // Quem pede vai entregar, talvez antes do próximo `sync`.
        slot.allow();
        slot.clone()
    }

    pub(crate) fn slot_of(&self, key: &TileKey) -> Option<VideoSlot> {
        self.slots.get(&(key.id.clone(), key.kind)).cloned()
    }

    /// A janelinha aberta, se houver. Ajustes e a escolha da tela estão no `App`.
    pub fn dialog(&self) -> Option<&Dialog> {
        self.dialog.as_ref()
    }

    /// O menu aberto, se houver.
    pub fn menu(&self) -> Option<&Menu> {
        self.menu.as_ref()
    }

    /// Os efeitos do `App` que são da tela. `false` se este não é.
    pub fn effect(&mut self, effect: &Effect) -> bool {
        match effect {
            Effect::ShowJambo { from, hit } => {
                let window = self.places.get(WINDOW).map_or(Size::ZERO, |w| w.size());
                let (still, now) = (self.still(), Instant::now());
                self.jambos
                    .receive(from, hit, &self.places, window, still, now);
            }
            Effect::ClearJambos => self.jambos.clear(),
            _ => return false,
        }
        true
    }

    /// Tab, Esc e a perda do foco.
    pub fn subscription(&self) -> Subscription<Message> {
        event::listen_with(|event, _, _| {
            let local = match event {
                Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => match key {
                    Key::Named(Named::Tab) if !modifiers.control() && !modifiers.alt() => {
                        Local::Step {
                            back: modifiers.shift(),
                        }
                    }
                    Key::Named(Named::Escape) => Local::Escape,
                    _ => return None,
                },
                Event::Window(window::Event::Unfocused) => Local::Blur,
                _ => return None,
            };
            Some(local.into())
        })
    }

    pub fn update(&mut self, message: Message, app: &App) -> Output {
        let mut out = Output::default();
        match message {
            Message::Act(action) => out.actions.push(action),
            Message::Answer(answer) => self.answer(answer, app, &mut out),
            Message::Local(local) => self.local(local, app, &mut out),
        }
        out
    }

    fn answer(&mut self, answer: Answer, app: &App, out: &mut Output) {
        match answer {
            Answer::Picked(result) => {
                let Some(person) = self.person() else {
                    return; // Fechou a janelinha enquanto escolhia.
                };
                match result {
                    Ok(None) => {}
                    Ok(Some((url, photo, motion))) => {
                        (person.avatar, person.error) = (Some(url.clone()), None);
                        person.motion = motion;
                        self.photos.retain(|(u, _)| *u != url);
                        self.photos.push((url, Shot::Ready(photo)));
                    }
                    Err(why) => {
                        tracing::warn!("foto escolhida: {why}");
                        person.error = Some(NO_PHOTO);
                    }
                }
            }
            Answer::PickedBanner(result) => {
                let Some(Dialog::Profile(person)) = &mut self.dialog else {
                    return; // Fechou a janelinha enquanto escolhia.
                };
                match result {
                    Ok(None) => {}
                    Ok(Some((url, photo))) => {
                        (person.banner, person.error) = (Some(url.clone()), None);
                        self.photos.retain(|(u, _)| *u != url);
                        self.photos.push((url, Shot::Ready(photo)));
                    }
                    Err(why) => {
                        tracing::warn!("banner escolhido: {why}");
                        person.error = Some(NO_BANNER);
                    }
                }
            }
            Answer::PhotoFailed(why) => {
                tracing::warn!("imagem escolhida: {why:?}");
                if let Some(person) = self.person() {
                    person.error = Some(why.text());
                }
            }
            Answer::Opened(url, photo) => {
                if photo.is_none() {
                    tracing::warn!(
                        "a foto ou o banner de alguém não abriu: fica a inicial ou a cor"
                    );
                }
                if let Some(slot) = self.photos.iter_mut().find(|(u, _)| *u == url) {
                    slot.1 = photo.map_or(Shot::Bad, Shot::Ready);
                }
            }
            Answer::Moving(motion, moving) => {
                if moving.is_none() {
                    tracing::warn!("a foto que se mexe de alguém não abriu: fica parada");
                }
                if let Some(slot) = self.moving.iter_mut().find(|(m, _)| *m == motion) {
                    slot.1 = moving;
                }
            }
            Answer::PickedSound(whose, which, result) => {
                let Some(settings) = &mut self.settings else {
                    return; // Fechou Ajustes enquanto escolhia: não troca o som de todos.
                };
                settings.sound_error = result.as_ref().err().map(|why| why.text());
                if let Ok(Some(data)) = result {
                    out.actions.push(set_sound(whose, which, Some(data)));
                }
            }
            Answer::Copied(ok) => {
                if let Some(settings) = &mut self.settings {
                    settings.copied = Some(ok);
                    settings.show_code |= !ok;
                } else if let Some(start) = &mut self.start {
                    start.copied = ok;
                    start.person.error = (!ok).then_some(NO_COPY);
                }
            }
            Answer::Random(bytes) => self.random(bytes, app, out),
            Answer::Usage(usage) => {
                if self.asked_usage {
                    self.usage = Some(usage);
                }
            }
            Answer::Thumb(id, photo) => {
                if self.share.is_some() {
                    self.thumbs.insert(id, photo);
                }
            }
        }
    }

    fn random(&mut self, bytes: Option<[u8; 16]>, app: &App, out: &mut Output) {
        let code = bytes.map(texts::new_group_code);
        if let Some(settings) = &mut self.settings {
            match code {
                Some(code) if settings.group == Some(GroupStep::Create) && !app.form.busy => {
                    settings.creating = true;
                    out.actions.push(Action::UseCode {
                        code,
                        created: true,
                    });
                }
                Some(_) => {}
                None => settings.no_random = true,
            }
        } else if let Some(start) = &mut self.start {
            start.person.error = code.is_none().then_some(NO_RANDOM);
            if let Some(code) = code {
                (start.code, start.created, start.copied) = (code, true, false);
            }
        }
    }

    /// Quem está com o nome e a foto abertos pra mudar.
    fn person(&mut self) -> Option<&mut Person> {
        match &mut self.dialog {
            Some(Dialog::Profile(person)) => Some(person),
            _ => self.start.as_mut().map(|start| &mut start.person),
        }
    }

    fn local(&mut self, local: Local, app: &App, out: &mut Output) {
        let recording = self.settings.as_ref().is_some_and(|s| s.recording);
        match local {
            Local::Step { back } => {
                if !recording {
                    out.task(iced::advanced::widget::operate(focus::step(back)).discard());
                }
            }
            Local::Escape => self.escape(app, out),
            Local::Blur => self.jambos.cancel(),
            Local::Alarm => self.alarm_rang(Instant::now(), out),
            Local::Trouble => out.asks.push(Ask::Report(ProblemId::Unexpected)),
            Local::TooBig => out.asks.push(Ask::Report(ProblemId::PictureUnreadable)),
            Local::Menu(menu) => {
                let same = self.menu.as_ref() == Some(&menu);
                self.menu = (!same).then_some(menu);
            }
            Local::VolumeOf { id, name, of, at } => {
                let place = iced::advanced::widget::operate(focus::locate(at));
                out.task(place.map(move |at| {
                    let (id, name) = (id.clone(), name.clone());
                    Local::Menu(Menu::Volume { id, name, of, at }).into()
                }));
            }
            Local::CloseMenu => self.menu = None,
            Local::Chosen(message) => {
                self.menu = None;
                match *message {
                    Message::Act(action) => out.actions.push(action),
                    Message::Local(local) => self.local(local, app, out),
                    Message::Answer(answer) => self.answer(answer, app, out),
                }
            }
            Local::Open(dialog) => {
                let named = matches!(dialog, Dialog::Name(_));
                (self.dialog, self.menu) = (Some(dialog), None);
                out.actions.push(Action::ClearForm);
                if named {
                    out.task(operation::focus(NAME_FIELD));
                    out.task(operation::select_all(NAME_FIELD));
                }
            }
            Local::CloseDialog => {
                self.dialog = None;
                out.actions.push(Action::ClearForm);
            }
            Local::CloseSettings => self.close_settings(app, out),
            Local::Name(name) => {
                let name: String = name.chars().take(MAX_NAME).collect();
                match &mut self.dialog {
                    Some(Dialog::Name(form)) => form.name = name,
                    _ => {
                        if let Some(person) = self.person() {
                            person.name = name;
                        }
                    }
                }
            }
            Local::Code(code) => {
                // Um a mais do que vale: cortado no limite, um código errado viraria outro.
                let code: String = code.chars().take(MAX_GROUP_CODE_CHARS + 1).collect();
                if let Some(settings) = &mut self.settings {
                    settings.new_code = code;
                } else if let Some(start) = &mut self.start {
                    (start.code, start.created) = (code, false);
                }
            }
            Local::AskCode => {
                if let Some(settings) = &mut self.settings {
                    settings.no_random = false;
                }
                out.asks.push(Ask::Random);
            }
            Local::CopyCode => {
                let code = match (&self.settings, &self.start) {
                    (None, Some(start)) => start.code.trim().to_owned(),
                    _ => app.profile.group_code.clone().unwrap_or_default(),
                };
                out.asks.push(Ask::Copy(code));
            }
            Local::PickPhoto => out.asks.push(Ask::PickPhoto),
            Local::DropPhoto => {
                if let Some(person) = self.person() {
                    (person.avatar, person.motion) = (None, None);
                }
            }
            Local::PickBanner => out.asks.push(Ask::PickBanner),
            Local::DropBanner => {
                if let Some(person) = self.person() {
                    person.banner = None;
                }
            }
            Local::Submit => self.submit(app, out),
            Local::AskDelete => {
                if let Some(Dialog::Name(form)) = &mut self.dialog {
                    form.deleting = true;
                }
            }
            Local::Delete => {
                if let Some(Dialog::Name(NameForm {
                    of: Naming::Channel(id),
                    deleting: true,
                    ..
                })) = &self.dialog
                {
                    if !app.form.busy {
                        out.actions.push(Action::DeleteChannel(id.clone()));
                    }
                }
            }
            Local::ToggleNumbers => {
                if let Some(Dialog::Links { numbers }) = &mut self.dialog {
                    *numbers = !*numbers;
                }
            }
            Local::Retry(id) => {
                self.retried = Some((id.clone(), Instant::now() + RETRY));
                out.actions.push(Action::Reconnect(id));
            }
            Local::Pick(id) => {
                if let Some(share) = &mut self.share {
                    share.source = Some(id);
                }
            }
            Local::ShareSound(sound) => {
                if let Some(share) = &mut self.share {
                    share.sound = sound;
                }
            }
            Local::Share(source) => {
                if let Some(share) = self.share {
                    let sound = share.sound;
                    out.actions.push(Action::ShareScreen { source, sound });
                }
            }
            Local::Silence(id) => {
                let (of, volume) = (SoundOf::Voice, 0.0);
                out.actions.push(Action::SetVolume { id, of, volume });
            }
            Local::Leave => out.actions.extend([Action::Collapse, Action::Leave]),
            Local::Hand(hand) => self.jambos.hand(hand, Instant::now()),
            _ => self.settings_local(local, app, out),
        }
    }

    fn settings_local(&mut self, local: Local, app: &App, out: &mut Output) {
        let Some(settings) = &mut self.settings else {
            return;
        };
        match local {
            Local::Tab(tab) => {
                (settings.tab, settings.recording, self.menu) = (tab, false, None);
                // Fora da aba, ninguém vê a barra: o microfone não fica aberto à toa.
                if tab != Tab::Audio && app.mic_test.running() {
                    out.actions.push(Action::StopMicTest);
                }
            }
            Local::Change(change) => {
                if matches!(change, Change::Key(_)) {
                    settings.recording = false;
                }
                out.actions.extend(settings.change(change, app));
            }
            Local::Record(on) => (settings.recording, settings.refused) = (on, false),
            Local::KeyRefused => settings.refused = true,
            Local::Apply | Local::ApplyAndClose => {
                settings.closing = local == Local::ApplyAndClose;
                settings.leaving = false;
                let prefs = Box::new(settings.prefs.clone());
                out.actions.push(Action::Apply(prefs));
            }
            Local::PickSound(whose, which) => {
                settings.sound_error = None;
                out.asks.push(Ask::PickSound(whose, which));
            }
            Local::DropSound(whose, which) => {
                settings.sound_error = None;
                out.actions.push(set_sound(whose, which, None));
            }
            Local::ShowCode(show) => settings.show_code = show,
            Local::Group(step) => {
                (settings.group, settings.no_random, settings.other) = (step, false, None);
                settings.new_code.clear();
                out.actions.push(Action::ClearForm);
                if step == Some(GroupStep::Join) {
                    out.task(operation::focus(CODE_FIELD));
                }
            }
            Local::Other(step) => {
                (settings.group, settings.other) = (None, step);
                out.actions.push(Action::ClearForm);
            }
            Local::EnterOther(code) => {
                let asked = settings.other == Some((code.clone(), OtherStep::Enter));
                let talking = app.call.channel.is_some() || app.call.joining.is_some();
                if talking && !asked {
                    (settings.group, settings.other) = (None, Some((code, OtherStep::Enter)));
                    out.actions.push(Action::ClearForm);
                } else if !app.form.busy {
                    let created = false;
                    out.actions.push(Action::UseCode { code, created });
                }
            }
            Local::ForgetOther(code) => {
                // Só depois de confirmar.
                if settings.other == Some((code.clone(), OtherStep::Forget)) && !app.form.busy {
                    out.actions.push(Action::ForgetGroup(code));
                }
            }
            Local::Go(view) => {
                out.actions.push(Action::Show(view));
                self.close_settings(app, out);
            }
            _ => {}
        }
    }

    /// Enter ou o botão principal da janelinha de cima.
    fn submit(&mut self, app: &App, out: &mut Output) {
        if app.form.busy {
            return;
        }
        let action = if let Some(settings) = &self.settings {
            code_ok(&settings.new_code).then(|| Action::UseCode {
                code: settings.new_code.clone(),
                created: false,
            })
        } else if let Some(dialog) = &self.dialog {
            match dialog {
                Dialog::Name(form) => {
                    let name = form.name.trim().to_owned();
                    (!name.is_empty()).then(|| match &form.of {
                        Naming::NewChannel => Action::CreateChannel(name),
                        Naming::Channel(id) => Action::RenameChannel {
                            id: id.clone(),
                            name,
                        },
                        Naming::Group => Action::RenameGroup(name),
                    })
                }
                Dialog::Profile(person) => {
                    let name = person.name.trim().to_owned();
                    (!name.is_empty()).then(|| Action::SaveProfile {
                        name,
                        avatar: person.avatar.clone(),
                        banner: person.banner.clone(),
                        motion: person.motion.clone(),
                    })
                }
                Dialog::Member(_) | Dialog::Links { .. } => None,
            }
        } else {
            let start = self.start.as_ref().filter(|start| start.ready());
            start.map(|start| Action::Start {
                name: start.person.name.trim().to_owned(),
                avatar: start.person.avatar.clone(),
                motion: start.person.motion.clone(),
                code: start.code.clone(),
            })
        };
        if let Some(action) = action {
            if let Some(person) = self.person() {
                person.error = None;
            }
            out.actions.push(action);
        }
    }

    /// Esc fecha só o que está por cima de tudo.
    fn escape(&mut self, app: &App, out: &mut Output) {
        if let Some(settings) = self.settings.as_mut().filter(|s| s.recording) {
            settings.recording = false;
        } else if self.jambos.holding() {
            self.jambos.cancel();
        } else if self.menu.take().is_some() {
        } else if self.settings.is_some() {
            self.close_settings(app, out);
        } else if app.call.picker.is_some() {
            out.actions.push(Action::CancelPicker);
        } else if self.dialog.is_some() {
            self.local(Local::CloseDialog, app, out);
        } else if app.expanded() {
            out.actions.push(Action::Collapse);
        }
    }

    fn close_settings(&mut self, app: &App, out: &mut Output) {
        if let Some(settings) = &mut self.settings {
            if settings.dirty(app) {
                settings.leaving = true;
            } else {
                out.actions.push(Action::CloseSettings);
            }
        }
    }

    pub(crate) fn retrying(&self, id: &str) -> bool {
        self.retried.as_ref().is_some_and(|(who, _)| who == id)
    }

    /// A tela dessa pessoa chega há um tempinho, e som nenhum veio junto.
    pub(crate) fn no_sound(&self, app: &App, key: &TileKey) -> bool {
        let since = self.showing.get(&(key.id.clone(), key.kind));
        !app.call.has_screen_sound(&key.id)
            && since.is_some_and(|since| since.elapsed() >= NO_SOUND)
    }

    /// Quando acordar pra algo sumir ou aparecer sozinho.
    pub(crate) fn alarm(&self, now: Instant) -> Option<Instant> {
        let retry = self.retried.as_ref().map(|(_, until)| *until);
        let screens = self
            .showing
            .iter()
            .filter(|((_, k), _)| *k == Video::Screen);
        let sounds = screens
            .map(|(_, since)| *since + NO_SOUND)
            .filter(|at| *at > now);
        self.jambos
            .deadline()
            .into_iter()
            .chain(retry)
            .chain(sounds)
            .min()
    }

    fn alarm_rang(&mut self, now: Instant, out: &mut Output) {
        self.retried.take_if(|(_, until)| *until <= now);
        let hits = self.jambos.tick(&self.places, self.still(), now);
        out.actions.extend(hits.into_iter().map(Action::Throw));
    }

    pub(crate) fn photo(&self, avatar: Option<&str>) -> Option<Photo> {
        let avatar = avatar?;
        let found = self.photos.iter().find(|(url, _)| url == avatar);
        found.and_then(|(_, shot)| match shot {
            Shot::Ready(photo) => Some(photo.clone()),
            Shot::Opening | Shot::Bad => None,
        })
    }

    /// Os quadros de uma foto que se mexe. Com o Windows pedindo menos movimento, ou sem ninguém
    /// olhando a janela, ela fica parada.
    pub(crate) fn moving(&self, motion: Option<&Blob>) -> Option<Moving> {
        let motion = motion.filter(|_| !self.still())?;
        let found = self.moving.iter().find(|(m, _)| m == motion);
        found.and_then(|(_, moving)| moving.clone())
    }

    /// O que deu errado com o nome, a foto ou o banner abertos pra mudar.
    pub(crate) fn person_error(&self, person: &Person) -> Option<&'static str> {
        let bad = |url: &String| self.photos.contains(&(url.clone(), Shot::Bad));
        let lost = |url: &Option<String>| url.as_ref().is_some_and(bad);
        let banner = || lost(&person.banner).then_some(LOST_BANNER);
        let photo = lost(&person.avatar).then_some(LOST_PHOTO);
        person.error.or(photo).or_else(banner)
    }

    pub(crate) fn thumb(&self, id: u64) -> Option<Photo> {
        self.thumbs.get(&id).cloned()
    }

    /// Acompanha o `App`. Chame depois de cada mudança nele, venha de onde vier.
    pub fn sync(&mut self, app: &App) -> Output {
        let mut out = Output::default();
        let (screen, now) = (app.screen(), Instant::now());

        if screen != Screen::Start {
            self.start = None;
        } else if self.start.is_none() {
            let profile = &app.profile;
            self.start = Some(Start {
                person: Person {
                    name: profile.name.clone().unwrap_or_default(),
                    avatar: profile.avatar.clone(),
                    motion: profile.motion.clone(),
                    banner: None,
                    error: None,
                },
                code: profile.group_code.clone().unwrap_or_default(),
                ..Start::default()
            });
        }
        self.sync_settings(app, &mut out);
        let closes = match &self.dialog {
            Some(Dialog::Name(_) | Dialog::Profile(_)) => app.form.done,
            Some(Dialog::Member(id)) => {
                screen != Screen::Channels || !app.members.iter().any(|m| m.id == *id)
            }
            Some(Dialog::Links { .. }) => app.call.channel.is_none(),
            None => false,
        };
        if closes {
            self.dialog = None;
            out.actions.push(Action::ClearForm);
        }
        match (&app.call.picker, &mut self.share) {
            (Some(_), share @ None) => {
                *share = Some(Share {
                    source: None,
                    sound: true,
                });
            }
            (None, Some(_)) => {
                self.share = None;
                self.thumbs.clear();
            }
            _ => {}
        }
        let numbers = matches!(self.dialog, Some(Dialog::Links { numbers: true }));
        if numbers != self.asked_usage {
            (self.asked_usage, self.usage) = (numbers, None);
            out.asks.push(Ask::Usage(numbers));
        }
        // O menu some junto com o botão que o abriu. Preso, comeria um Esc e reabriria
        // sozinho na volta.
        let has_place = match &self.menu {
            Some(Menu::CamQuality | Menu::ScreenQuality) => in_call(app),
            Some(Menu::Select(_)) => app.panel.open,
            Some(Menu::Volume { id, .. }) => {
                screen == Screen::Channels && app.members.iter().any(|m| m.id == *id)
            }
            None => true,
        };
        if !has_place {
            self.menu = None;
        }
        if self.dialog.is_some() || self.settings.is_some() || self.share.is_some() {
            // Travada, a tela não fica sabendo que o botão do mouse foi solto.
            self.jambos.cancel();
        }
        self.sync_tiles(app, now);
        self.sync_photos(app, &mut out);
        out
    }

    fn sync_settings(&mut self, app: &App, out: &mut Output) {
        if !app.panel.open {
            if self.settings.take().is_some() {
                self.menu = None;
            }
            return;
        }
        let settings = self
            .settings
            .get_or_insert_with(|| Settings::new(app.prefs()));
        settings.follow(app.prefs());
        if app.form.done && settings.other.is_some() {
            (settings.other, settings.copied) = (None, None);
        }
        if app.form.done && settings.group.is_some() {
            settings.show_code |= settings.creating;
            (settings.group, settings.copied) = (None, None);
            settings.new_code.clear();
        }
        if !app.form.busy {
            settings.creating = false;
        }
        if settings.closing && !app.panel.applying {
            settings.closing = false;
            if app.panel.applied && app.panel.errors.is_empty() {
                out.actions.push(Action::CloseSettings);
            }
        }
    }

    fn sync_tiles(&mut self, app: &App, now: Instant) {
        let tiles = app.tiles();
        for tile in &tiles {
            self.slot(&tile.key.id, tile.key.kind);
        }
        let pictures: BTreeSet<_> = tiles
            .iter()
            .filter(|t| t.picture)
            .map(|t| (t.key.id.clone(), t.key.kind))
            .collect();
        // Só ao parar: o primeiro quadro pode chegar antes de o `App` saber dele.
        self.showing.retain(|key, _| {
            let stays = pictures.contains(key);
            if let Some(slot) = self.slots.get(key).filter(|_| !stays) {
                slot.clear();
            }
            stays
        });
        for key in pictures {
            self.showing.entry(key).or_insert(now);
        }
        // O quadro vem direto da pessoa, e a notícia de que ela ligou a câmera dá a volta
        // pelo grupo: pode chegar depois. Por isso só fecha quem não vai ser visto.
        for (key, slot) in &self.slots {
            let (id, kind) = key;
            let sends = |m: &MemberView| match kind {
                Video::Cam => m.cam,
                Video::Screen => m.screen,
            };
            let seen = *id == app.profile.id || app.watching(id, *kind);
            if app.call.channel.is_none() || !seen {
                self.sending.remove(key);
                slot.shut();
            } else if app.members.iter().any(|m| m.id == *id && sends(m)) {
                self.sending.insert(key.clone());
                slot.open();
            } else if self.sending.remove(key) {
                slot.rest(now + LEFTOVER);
            } else {
                slot.allow();
            }
        }

        let here = in_call(app);
        let mut seen: BTreeSet<String> = BTreeSet::new();
        if here {
            seen.insert(jambos::CALL.into());
            let stage = app.stage();
            let strip = app.saved().strip_open;
            for tile in &tiles {
                if stage.is_empty() || strip || stage.contains(tile) {
                    seen.insert(jambos::tile_key(&tile.key.id, tile.key.kind));
                }
            }
        }
        let ours = |key: &str| key == jambos::CALL || key.starts_with(jambos::TILE);
        self.places.keep(|key| !ours(key) || seen.contains(key));
    }

    /// Pede as fotos novas, uma vez cada, e esquece as que ninguém usa.
    fn sync_photos(&mut self, app: &App, out: &mut Output) {
        let person = match &self.dialog {
            Some(Dialog::Profile(person)) => Some(person),
            _ => self.start.as_ref().map(|s| &s.person),
        };
        let members = app.members.iter().map(|m| &m.avatar);
        let mine = [Some(&app.profile.avatar), person.map(|p| &p.avatar)];
        let used: Vec<&String> = members
            .chain(mine.into_iter().flatten())
            .flatten()
            .collect();
        // Os banners são grandes: só abre o que está na tela.
        let banner = match &self.dialog {
            Some(Dialog::Profile(person)) => person.banner.as_ref(),
            Some(Dialog::Member(id)) => {
                let member = app.members.iter().find(|m| m.id == *id);
                member.and_then(|m| m.banner.as_ref())
            }
            _ => None,
        };
        self.photos
            .retain(|(url, _)| used.contains(&url) || banner == Some(url));
        let asks = used.into_iter().map(|url| (url, false));
        for (url, banner) in asks.chain(banner.map(|url| (url, true))) {
            if !self.photos.iter().any(|(u, _)| u == url) {
                self.photos.push((url.clone(), Shot::Opening));
                let url = url.clone();
                out.asks.push(if banner {
                    Ask::OpenBanner(url)
                } else {
                    Ask::OpenPhoto(url)
                });
            }
        }
        // Abertos, os quadros pesam uns 2 MB: só os de quem está na sua chamada ou na janelinha.
        let here = app.call.channel.as_deref();
        let here = here.map(|channel| app.in_channel(channel));
        let open = match &self.dialog {
            Some(Dialog::Member(id)) => app.members.iter().find(|m| m.id == *id),
            _ => None,
        };
        let motions: Vec<&Blob> = (here.iter().flatten().copied())
            .chain(open)
            .filter_map(|m| m.motion.as_ref())
            .chain(person.and_then(|p| p.motion.as_ref()))
            .collect();
        self.moving.retain(|(motion, _)| motions.contains(&motion));
        for motion in motions {
            if !self.moving.iter().any(|(m, _)| m == motion) {
                self.moving.push((motion.clone(), None));
                out.asks.push(Ask::OpenMotion(motion.clone()));
            }
        }
    }
}

/// A chamada está na tela, com os quadros e os controles.
fn in_call(app: &App) -> bool {
    app.screen() == Screen::Channels && app.call.channel.as_deref() == Some(app.selected())
}

/// O nome da janela inteira em `Places`.
pub(crate) const WINDOW: &str = "window";

impl From<Answer> for Message {
    fn from(answer: Answer) -> Self {
        Self::Answer(answer)
    }
}
