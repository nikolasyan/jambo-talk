//! O que entra e o que sai das regras: a pessoa age (`Action`), algo acontece (`Event`), e
//! `App` responde com o que fazer (`Effect`), na ordem em que tem que ser feito.

use jambo_core::{sounds::Which, Blob, CoreEvent, GroupView, MemberView, NetReport, ProfileView};
use serde::{Deserialize, Serialize};

use crate::{
    links::LinkNumbers,
    net::{NoticeAction, WindowsPage},
    problems::ProblemId,
    settings::{Denoise, Echo, Listed, MySounds, Prefs, Quality, Saved, VideoPreset, VoiceMode},
};

pub type PeerId = String;

/// Número de um pedido (abrir um aparelho, tocar um som). A resposta traz o mesmo número:
/// uma que chega atrasada não se passa pela atual.
pub type Ticket = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Video {
    Cam,
    Screen,
}

/// O que um PC conta pro outro pela trilha de controle, sempre por inteiro: o último vale.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerState {
    /// Está segurando a tecla do apertar pra falar, e a voz está saindo.
    pub talking: bool,
    /// De quem está vendo a tela agora.
    pub viewing: Vec<PeerId>,
    /// Quer receber a câmera e a tela de quem lê isto.
    pub wants_cam: bool,
    pub wants_screen: bool,
}

/// O que uma pessoa diz que está mandando.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sending {
    pub cam: bool,
    pub screen: bool,
    pub screen_sound: bool,
}

/// Um jambo que acertou o quadro de alguém, com o ponto de 0 a 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub at: PeerId,
    pub kind: Video,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Channels,
    Diagnostics,
    /// Nome, foto e código do grupo.
    Start,
}

/// Qual volume: o da voz de alguém ou o do som da tela dele.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SoundOf {
    Voice,
    Screen,
}

/// O que a pessoa fez.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    // Grupo e perfil. O resultado aparece em `App::form`.
    /// O botão da tela de entrada.
    Start {
        name: String,
        avatar: Option<String>,
        /// Os quadros da foto, se ela se mexe (`jambo_core::motion`).
        motion: Option<Blob>,
        code: String,
    },
    SaveProfile {
        name: String,
        avatar: Option<String>,
        banner: Option<String>,
        motion: Option<Blob>,
    },
    /// Entra em outro grupo, ou num que acabou de criar (`created`).
    UseCode {
        code: String,
        created: bool,
    },
    /// Apaga um dos outros grupos deste PC, pelo código.
    ForgetGroup(String),
    CreateChannel(String),
    RenameChannel {
        id: String,
        name: String,
    },
    DeleteChannel(String),
    RenameGroup(String),
    /// Troca um som do grupo, pra todos. `None` volta ao som do app.
    SetGroupSound {
        which: Which,
        data: Option<Blob>,
    },
    /// Troca um som só neste PC. `None` volta a ouvir o do grupo.
    SetMySound {
        which: Which,
        data: Option<Blob>,
    },
    /// Ouvir o aviso de entrada ou saída: o de quem, ou o do app, nesse volume, antes mesmo de
    /// aplicar. O do grupo toca mesmo com eles desligados.
    HearSound {
        which: Which,
        from: Option<Whose>,
        volume: f32,
    },
    /// Abriu ou fechou uma janelinha: o resultado da anterior some.
    ClearForm,

    // Chamada.
    Join(String),
    Leave,
    ToggleMute,
    ToggleDeafen,
    ToggleCam,
    /// Para de compartilhar, desiste de uma que ainda abre ou mostra a escolha.
    ToggleScreen,
    /// Escolheu a tela ou janela. `sound` vem ligado de fábrica na escolha.
    ShareScreen {
        source: u64,
        sound: bool,
    },
    CancelPicker,
    DismissScreenNote,
    SetCamQuality(Quality),
    SetScreenQuality(Quality),
    /// Começa ou para de receber o vídeo de alguém.
    Watch {
        id: PeerId,
        kind: Video,
        on: bool,
    },
    /// "Tentar de novo" em Conexões.
    Reconnect(PeerId),
    /// Um jambo seu acertou alguém.
    Throw(Hit),

    // Volumes. Só mudam pra você.
    SetVolume {
        id: PeerId,
        of: SoundOf,
        volume: f32,
    },
    /// Pegou no controle de volume da tela: guarda como estava, pra religar igual.
    GrabVolume(PeerId),
    ToggleScreenMute(PeerId),
    /// "Tirar o ruído desta pessoa".
    ToggleClean(PeerId),

    // Telas.
    /// Clicou no nome do canal.
    Select(String),
    Show(View),
    /// Clicou num quadro (`App::tiles`) ou na foto de alguém.
    OpenTile(crate::tiles::TileKey),
    OpenPerson(PeerId),
    ToggleExpanded,
    ToggleDivided,
    Collapse,
    ToggleMembers,
    ToggleStrip,
    ToggleOnlySharing,
    ToggleBasket,

    // Ajustes.
    OpenSettings,
    CloseSettings,
    Apply(Box<Prefs>),
    /// Mudou algo na cópia: o resultado do último "Aplicar" some.
    EditSettings,
    /// Testa o que está na cópia (`Prefs::mic_tune`), antes de aplicar.
    TestMic {
        device: Option<String>,
        tune: MicTune,
    },
    /// Mexeu no ruído, no corte ou no eco com o teste aberto: vale na hora.
    TuneMicTest(MicTune),
    StopMicTest,
    TestSound(Option<String>),
    CheckUpdate,
    InstallUpdate,
    OpenLogs,
    OpenWindows(WindowsPage),
    ExportDiagnostics,

    // Avisos.
    CloseAlert(ProblemId),
    DismissNotice,
    Notice(NoticeAction),
    /// "Testar de novo", no diagnóstico.
    TestAgain,

    // O programa.
    /// "Tentar de novo", na tela de erro (`Screen::Fatal`).
    Restart,
    /// Fechar de verdade: o botão da tela de erro, o "Sair" da bandeja ou o Windows
    /// desligando. Sai da chamada, grava o que falta e termina com `Effect::Quit`.
    Quit,
}

/// Um comando pro núcleo (`jambo_core::Node`). O próximo só sai depois da resposta deste, ou
/// quando o prazo dela vence. Mesmo assim, execute um depois do outro, na ordem.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeCmd {
    Join(String),
    Leave,
    Media {
        mic: bool,
        cam: bool,
        screen: bool,
    },
    SetCode(String),
    ForgetGroup(String),
    SaveProfile {
        name: String,
        avatar: Option<String>,
        banner: Option<String>,
        motion: Option<Blob>,
    },
    SetSound {
        which: Which,
        data: Option<Blob>,
    },
    CreateChannel(String),
    RenameChannel {
        id: String,
        name: String,
    },
    DeleteChannel(String),
    RenameGroup(String),
    Recheck,
    /// Conta pro grupo que essa versão do app está publicada.
    TellRelease(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum NodeReply {
    Done,
    /// O id do canal criado.
    Channel(String),
    /// De `SetCode`, `ForgetGroup` e `SaveProfile`.
    Profile(ProfileView),
}

/// Uma tela ou janela que dá pra compartilhar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: u64,
    pub name: String,
    pub is_window: bool,
}

/// Por que a tecla de falar não ficou com o app. Os mesmos casos do `jambo-pc`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyError {
    /// Outro programa já usa essa tecla.
    Taken,
    /// Este teclado não tem essa tecla.
    Unknown,
    /// O Windows não respondeu a tempo.
    NoAnswer,
    /// Outro motivo, com o texto pro registro.
    Other(String),
}

/// Por que a tela vai sem som.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Silence {
    /// A pessoa desligou a opção.
    NotAsked,
    /// Este Windows não separa o som da tela da voz da galera.
    NotSplit,
    /// O som não abriu por outro motivo: a compressão, uma janela sem dono conhecido, o
    /// Windows que não respondeu.
    Broken,
    /// A janela é do próprio app ou de quem abriu ele.
    OwnWindow,
    /// O vigia achou a voz da galera no som da tela, e cortou.
    Leaking,
    /// A captura do som caiu no meio.
    Stopped,
}

/// Por que a ligação com alguém não dá certo. Os mesmos casos do `jambo-core`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkFailure {
    /// Nenhum caminho de rede até a pessoa.
    Unreachable,
    /// O app dela ainda não viu você neste canal.
    NotSeen,
    /// Parou de responder.
    Silent,
    /// Chegaram dados estragados dela.
    BadData,
    /// O app dela recusou o que chegou daqui.
    Refused,
    /// A outra pessoa fechou.
    ClosedThere,
    /// O seu perfil está aberto em outro PC, e ela já fala com ele.
    OpenElsewhere,
}

/// Como está uma ligação com alguém. Quem liga, tenta de novo e conta é o `jambo-core`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    Connecting,
    /// De pé, de um PC pro outro.
    Direct,
    /// De pé, pelo servidor do meio do caminho.
    Relayed,
    /// Caiu, e está voltando.
    Reconnecting,
    /// Já tentou algumas vezes, e continua tentando.
    Failed(LinkFailure),
    /// A versão dessa pessoa é antiga e não conversa com esta.
    NeedsUpdate,
    /// A dela é mais nova e não conversa com esta: quem precisa atualizar sou eu.
    MineIsOld,
}

impl LinkState {
    /// Dá pra conversar agora.
    pub fn is_up(self) -> bool {
        matches!(self, Self::Direct | Self::Relayed)
    }
}

/// O que o `jambo-core` mediu de uma ligação. Vem uma vez por segundo.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Measure {
    /// Quanto dá pra mandar pra essa pessoa, em bits por segundo. `None` até haver medida de
    /// verdade: sem ela, só vai a voz.
    pub up_bps: Option<u64>,
    /// `up_bps` é só um piso: nada mostrou até onde a internet vai, porque a imagem usa pouco.
    pub up_floor: bool,
    pub rtt_ms: Option<f32>,
    /// Quanto o que sai daqui espera numa fila do caminho.
    pub queue_ms: Option<f32>,
    /// Parte do que saiu que se perdeu, de 0 a 1.
    pub loss: Option<f32>,
    /// Parte do que vinha dela que se perdeu, de 0 a 1.
    pub loss_in: Option<f32>,
    /// Segundos sem chegar voz de quem diz que está mandando. `None` com a pessoa calada: no
    /// mudo, ou com a tecla solta, não sai pacote nenhum.
    pub silent_secs: Option<u64>,
}

/// Por que um aparelho de som não abriu ou parou. Os mesmos casos do `jambo-media`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceError {
    /// O Windows não tem nenhum desse tipo.
    NoDevice,
    /// Foi desconectado ou desligado.
    Gone,
    /// Outro programa usa ele sozinho.
    Busy,
    /// A privacidade do Windows não deixa.
    Blocked,
    /// O serviço de som do Windows está parado.
    ServiceStopped,
    NoAnswer,
    Other(String),
}

/// Por que a câmera ou a tela não abriu ou parou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureError {
    /// Fecharam a janela compartilhada.
    WindowClosed,
    /// O monitor compartilhado foi desconectado ou desligado.
    MonitorGone,
    /// A janela está minimizada, e não dá pra começar assim. No meio, é `CapturePaused`.
    Minimized,
    /// Não há câmera, ou ela foi desconectada.
    CameraGone,
    CameraBusy,
    /// A privacidade do Windows não deixa.
    CameraBlocked,
    /// A câmera não tem um formato que o app entenda.
    CameraFormat,
    /// Este PC não comprime vídeo, nem na placa nem no processador.
    NoCodec,
    NoAnswer,
    Other(String),
}

/// Por que a imagem da sua tela parou sem ter acabado. Volta sozinha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    /// A janela está minimizada.
    Minimized,
    /// Um jogo tomou a tela só pra ele.
    ExclusiveGame,
    /// O Windows não está deixando copiar a tela.
    Blocked,
}

/// Por que esse aparelho abriu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenedBy {
    /// É o que foi pedido.
    Asked,
    /// O escolhido não está conectado; este é o padrão do Windows.
    Fallback,
    /// O escolhido reapareceu.
    Back,
    /// O padrão do Windows mudou.
    DefaultMoved,
    /// Voltou depois de uma queda.
    Recovered,
}

/// O que o `jambo-media` conta do microfone ou da saída de som. Cada `OpenMic` e cada
/// `OpenSpeaker` tem que ter uma resposta: `Opened`, `Refused` ou `Missing`.
///
/// `ask` é o número do último pedido já atendido. Com um número velho, o aviso conta o que
/// houve com o aparelho, mas não responde ao pedido de agora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceEvent {
    Opened {
        ask: u32,
        name: String,
        by: OpenedBy,
    },
    /// A troca não deu certo, e o de antes continua.
    Refused {
        ask: u32,
        /// `Asked` é o pedido da pessoa. O resto são trocas sozinhas.
        by: OpenedBy,
        error: DeviceError,
    },
    /// Parou sozinho. Já está procurando outro: depois vem `Opened` ou `Missing`.
    Lost {
        ask: u32,
        name: String,
        error: DeviceError,
    },
    /// Não há nenhum aberto. Continua tentando.
    Missing { ask: u32, error: DeviceError },
    /// Não dá pra saber se os aparelhos mudaram.
    Blind,
}

/// O que aconteceu fora das regras.
#[derive(Debug, Clone)]
pub enum Event {
    // Núcleo.
    /// Ligou, com o estado inteiro.
    NodeReady {
        profile: ProfileView,
        group: GroupView,
        members: Vec<MemberView>,
        report: NetReport,
    },
    /// Não ligou, ou parou no meio: o app não tem como seguir. Sai da chamada, se havia uma.
    NodeFailed(String),
    /// A resposta de um `Effect::Node`, com o número dele.
    NodeDone {
        ticket: Ticket,
        result: Result<NodeReply, String>,
    },
    Core(CoreEvent),
    /// O Windows ganhou ou perdeu a internet.
    Internet(bool),

    // Outras pessoas. Pode chegar antes da lista do canal: fica guardado até ela vir.
    /// O estado de uma ligação. Repetir o mesmo não faz nada.
    Link {
        id: PeerId,
        state: LinkState,
        /// Quantas vezes já se tentou de novo.
        attempts: u32,
    },
    /// O `jambo-core` soltou essa pessoa: ela sumiu da lista de ligações dele
    /// (`Media::links`). Até lá, quem some da presença continua no canal.
    LinkGone(PeerId),
    /// Uma vez por segundo pra cada ligação de pé.
    Measure {
        id: PeerId,
        measure: Measure,
        /// Pro "Ver números" de Conexões.
        numbers: LinkNumbers,
    },
    Peer {
        id: PeerId,
        state: PeerState,
    },
    Jambo {
        from: PeerId,
        hit: Hit,
    },
    /// A pessoa avisou o que está mandando. Não quer dizer que já chegou.
    Sending {
        id: PeerId,
        sending: Sending,
    },
    /// Chegou o primeiro quadro, já pronto pra mostrar, ou parou de chegar.
    Video {
        id: PeerId,
        kind: Video,
        on: bool,
    },
    /// A imagem dessa pessoa chega, mas este PC não consegue abrir (`on`), ou voltou a
    /// conseguir.
    Unreadable {
        id: PeerId,
        kind: Video,
        on: bool,
    },
    /// O perfil dessa pessoa está aberto em dois PCs. O `jambo-core` repete enquanto durar.
    OpenTwice(PeerId),

    // Som.
    /// O microfone da chamada.
    Mic(DeviceEvent),
    /// A saída de som da chamada.
    Speaker(DeviceEvent),
    /// O microfone de um `OpenMicTest` abriu, com o nome dele, ou não.
    MicTestOpened {
        ticket: Ticket,
        result: Result<String, DeviceError>,
    },
    /// O microfone em teste parou depois de aberto.
    MicTestLost {
        ticket: Ticket,
        error: DeviceError,
    },
    /// O nível do microfone em teste, em dB.
    MicTestLevel(f32),
    /// A altura do som de quem está na chamada, em dB, a cada 100 ms, mais ou menos. A sua é
    /// a do microfone já limpo, antes do corte, do volume e do mudo.
    Levels(Vec<(PeerId, f32)>),
    /// O som pedido acabou, foi cortado por outro ou não tocou.
    SoundDone {
        ticket: Ticket,
        result: Result<(), String>,
    },
    /// Pode vir a qualquer hora, sem `Effect::ListDevices`: quando algo é plugado, por exemplo.
    Devices(Listed),

    // Câmera e tela.
    Screens(Result<Vec<Source>, String>),
    CaptureOpened {
        ticket: Ticket,
        /// Só da tela: por que ela vai sem som, ou `None` se o som vai junto.
        silence: Option<Silence>,
    },
    CaptureFailed {
        ticket: Ticket,
        error: CaptureError,
    },
    /// Parou depois de aberta, e não volta sozinha.
    CaptureLost {
        ticket: Ticket,
        error: CaptureError,
    },
    /// A imagem da sua tela parou por um motivo que passa.
    CapturePaused {
        ticket: Ticket,
        why: Pause,
    },
    CaptureResumed(Ticket),
    /// Quem comprime essa captura: a placa de vídeo ou o processador. Com as duas versões
    /// ligadas, basta uma no processador pra ser `false`.
    Encoder {
        ticket: Ticket,
        on_card: bool,
    },
    /// Quantos quadros por segundo a fonte deu e quantos saíram comprimidos, na versão mais
    /// rápida. Uma vez por segundo. Uma tela parada dá poucos, e isso não é lentidão.
    Frames {
        ticket: Ticket,
        came: f32,
        sent: f32,
    },
    /// O som da tela parou no meio. A imagem continua.
    ScreenSilenced {
        ticket: Ticket,
        why: Silence,
    },

    // Tecla do apertar pra falar.
    KeyHeld {
        ticket: Ticket,
        result: Result<(), KeyError>,
    },
    KeyReleased {
        ticket: Ticket,
        result: Result<(), String>,
    },
    /// Apertou ou soltou, ou a resposta de um `Effect::CheckKey`.
    Key {
        down: bool,
    },

    // Programa.
    /// A janela do app apareceu ou sumiu (bandeja, minimizada).
    WindowShown(bool),
    SettingsSaved(Result<(), String>),
    /// A versão que está publicada, nova ou não. Vem antes do `UpdateFound`.
    UpdatePublished(String),
    /// A versão nova que existe, ou `None`.
    UpdateFound(Result<Option<String>, String>),
    /// De 0 a 1.
    UpdateProgress(f32),
    UpdateDownloaded(Result<(), String>),
    /// Só chega se falhar: dando certo, o app fecha.
    InstallFailed(String),
    /// O nome do arquivo, na pasta Downloads.
    Exported(Result<String, String>),
    /// Um problema que não muda nada aqui além do aviso (redução de ruído que não ligou,
    /// placa de vídeo que se perdeu, pasta que não abriu...).
    Problem(ProblemId),
    /// Esse problema acabou.
    Solved(ProblemId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// Avisos do canal. Um corta o outro.
    Entered,
    Left,
    /// Toques: respostas curtas a um clique. Um corta o outro, mas não corta um aviso.
    On,
    Off,
    Watch,
    ViewerCame,
    ViewerLeft,
    /// Alguém do canal começou a compartilhar a tela.
    ScreenStarted,
    /// A tela que você via acabou.
    ScreenEnded,
    /// O botão "Testar som".
    Test,
    /// O botão "Ouvir" dos sons de entrada e saída. `None` é o do app.
    Hear(Option<Whose>, Which),
}

/// De quem é um som escolhido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    /// Do grupo todo.
    Group,
    /// Só deste PC.
    Mine,
}

/// Como tratar a voz que sai.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MicTune {
    pub volume: f32,
    /// `None` deixa o ruído passar.
    pub noise: Option<Denoise>,
    /// Corta o que ficar abaixo disto, em dB.
    pub gate: Option<f32>,
    pub echo: Echo,
}

impl MicTune {
    /// O som como vem do aparelho, só pra saber se ele abre.
    pub(crate) const RAW: Self = Self {
        volume: 1.0,
        noise: None,
        gate: None,
        echo: Echo::Nunca,
    };
}

/// Qual das duas compressões uma pessoa recebe.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    #[default]
    Off,
    Light,
    Good,
}

/// O que mandar pra uma pessoa, fora a voz, que vai sempre. Trocar de versão começa por um
/// quadro-chave.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sends {
    pub cam: Level,
    pub screen: Level,
    pub screen_sound: bool,
}

/// Uma compressão ligada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Encoding {
    /// Teto: uma imagem menor não é esticada.
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
}

impl Encoding {
    /// Movimento (jogo): na falta de banda, segura os quadros e baixa a nitidez.
    /// O resto é texto e imagem parada: o contrário.
    pub fn is_motion(&self) -> bool {
        self.fps >= 60
    }
}

impl From<VideoPreset> for Encoding {
    fn from(p: VideoPreset) -> Self {
        Self {
            width: p.width,
            height: p.height,
            fps: p.fps,
            bitrate: p.max_bitrate,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogMoment {
    Joined,
    Measure,
    Left,
}

/// O seu lado da chamada, pro registro de desempenho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallState {
    pub mic: bool,
    pub cam: bool,
    pub screen: bool,
    pub voice: VoiceMode,
}

/// O que fazer fora das regras.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Node {
        ticket: Ticket,
        cmd: NodeCmd,
    },
    /// Liga o núcleo de novo, depois de um `Event::NodeFailed`. A resposta é `NodeReady` ou
    /// outro `NodeFailed`.
    StartNode,

    // Outras pessoas. Quem se liga com quem é com o `jambo-core`.
    /// Recomeça a ligação com essa pessoa, mesmo de pé.
    Reconnect(PeerId),
    /// Pela trilha de controle.
    Tell {
        to: PeerId,
        state: PeerState,
    },
    /// Pra todo mundo da chamada, uma vez só.
    Toss(Hit),
    Send {
        to: PeerId,
        sends: Sends,
    },

    // Som.
    /// Abre ou troca o microfone da chamada, sem fechar o de antes até o novo abrir. Em
    /// `device`, `None` é o padrão do Windows. A resposta vem em `Event::Mic`, com o mesmo
    /// `ask`. Antes dele vem sempre um `Transmit`.
    OpenMic {
        ask: u32,
        device: Option<String>,
    },
    /// Fecha, ou desiste de abrir. Não tem resposta.
    CloseMic {
        ask: u32,
    },
    TuneMic(MicTune),
    /// Solta ou cala a voz. Calada, nenhum pacote sai. Pode repetir o que já valia.
    Transmit(bool),
    /// A pessoa pediu pra voltar a ser ouvida depois que o microfone parou. Vem logo antes
    /// do `Transmit(true)`.
    ResumeMic,
    /// Abre um microfone à parte, que nunca vai pra rede: o teste de Ajustes, o do diagnóstico
    /// e pra conferir a escolha, na chamada ou fora dela. Só vale o aparelho pedido: se ele não
    /// está conectado, é `DeviceError::Gone`, e não o padrão.
    OpenMicTest {
        ticket: Ticket,
        device: Option<String>,
        tune: MicTune,
    },
    /// Muda o tratamento do microfone em teste, sem reabrir.
    TuneMicTest {
        ticket: Ticket,
        tune: MicTune,
    },
    CloseMicTest(Ticket),
    /// Abre ou troca a saída da chamada. Em `device`, `None` é a padrão do Windows. A
    /// resposta vem em `Event::Speaker`, com o mesmo `ask`.
    OpenSpeaker {
        ask: u32,
        device: Option<String>,
    },
    CloseSpeaker {
        ask: u32,
    },
    /// Cala ou solta a galera inteira, voz e som de tela, inclusive quem ainda não está na
    /// lista. Os sons do app continuam. O programa começa com tudo solto.
    Silence(bool),
    /// Volume de alguém aqui. 0 é mudo. Não muda com o `Silence`.
    Gain {
        id: PeerId,
        of: SoundOf,
        gain: f32,
    },
    /// Tira ou não, aqui, o ruído de fundo da voz de alguém.
    Clean {
        id: PeerId,
        on: bool,
    },
    /// Os sons de entrada e saída escolhidos. Vale o só deste PC, depois o do grupo, depois o do
    /// app: um que não abre é como se não existisse. Com `on` desligado, os do grupo valem só
    /// pro `Sound::Hear`.
    ChosenSounds {
        mine: MySounds,
        enter: Option<Blob>,
        leave: Option<Blob>,
        on: bool,
    },
    Play {
        ticket: Ticket,
        sound: Sound,
        /// A escolhida. Se não está conectada, toca na padrão, menos no `Sound::Test`.
        speaker: Option<String>,
        /// 1 é como o som é.
        volume: f32,
    },

    // Câmera e tela.
    OpenCam {
        ticket: Ticket,
        device: Option<String>,
        preset: VideoPreset,
    },
    ListScreens,
    OpenScreen {
        ticket: Ticket,
        source: u64,
        sound: bool,
        preset: VideoPreset,
    },
    /// Fecha, ou desiste de abrir.
    CloseCapture(Ticket),
    /// Que compressões manter ligadas pra essa captura, com o tamanho, os quadros por segundo
    /// e a taxa de agora. `None` desliga. Muda sem reabrir a captura.
    Encode {
        ticket: Ticket,
        kind: Video,
        good: Option<Encoding>,
        light: Option<Encoding>,
    },

    // Tecla. Uma ordem por vez.
    HoldKey {
        ticket: Ticket,
        key: String,
    },
    /// Solta a que estiver com o app, se houver.
    ReleaseKey(Ticket),
    /// Pergunta ao Windows se a tecla segue apertada, e responde com `Event::Key`. Vem a cada
    /// segundo enquanto ela está apertada: sem isto, um aviso perdido te deixaria no ar.
    CheckKey,

    // Programa.
    SaveSettings(Box<Saved>),
    ListDevices,
    CheckUpdate,
    DownloadUpdate,
    InstallUpdate,
    OpenLogs,
    OpenWindows(WindowsPage),
    /// Junta este resumo com os logs, sem IPs nem o código do grupo, em Downloads.
    Export(String),
    LogCall(LogMoment, CallState),
    /// Mostra um jambo que alguém arremessou.
    ShowJambo {
        from: PeerId,
        hit: Hit,
    },
    /// Tira da tela os jambos voando e os respingos.
    ClearJambos,
    /// Fecha o programa, depois de executar o que veio antes.
    Quit,
}
