//! A chamada: entrar e sair, mudo, câmera, tela, quem está no canal e o que vai pra cada um.
//!
//! As ações só mudam o estado. No fim de cada uma, `settle` compara o que tem que estar
//! valendo com o que já foi pedido e manda só a diferença. Assim, por mais que as coisas se
//! cruzem, o que está ligado fora daqui segue o estado de agora.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use jambo_core::{sounds::Which, MemberView};

use crate::{
    app::App,
    audience::Audience,
    budget::{Ask, Asks, Budget, CutReason, Plan},
    cx::SoundWait,
    here::{who_is_here, with_held, Here},
    io::{
        CallState, CaptureError, DeviceError, DeviceEvent, Effect, Encoding, KeyError, Level,
        LinkFailure, LinkState, LogMoment, Measure, MicTune, NodeCmd, OpenedBy, Pause, PeerId,
        PeerState, Sending, Sends, Silence, Sound, SoundOf, Source, Ticket, Video,
    },
    links::{Limit, LinkNumbers, LinkSample, VideoNumbers},
    mic::{Mic, DEVICE_WAIT},
    problems::ProblemId,
    settings::{Quality, VideoPreset, VoiceMode},
    texts::shortcut_label,
};

/// Acima disso, a câmera em qualidade alta ou fluida cai pra média (ADR 0004).
const MAX_HD_CAMS: usize = 3;

/// O que uma pessoa contou ainda vale por este tempo depois que a ligação cai: ela costuma
/// voltar.
const SHORT_DROP: Duration = Duration::from_secs(5);

/// Quanto esperar a câmera e a tela abrirem, e a lista de telas.
const CAM_WAIT: Duration = Duration::from_secs(10);
const SCREEN_WAIT: Duration = Duration::from_secs(15);
const PICKER_WAIT: Duration = Duration::from_secs(10);

/// Quanto esperar o Windows dar ou soltar a tecla de falar.
const KEY_WAIT: Duration = Duration::from_secs(5);
/// De quanto em quanto tempo conferir se ela segue apertada.
const KEY_CHECK: Duration = Duration::from_secs(1);

/// Por quanto tempo vale o aviso de um perfil aberto em dois PCs. O outro PC tenta entrar a
/// cada 30 s.
const TWICE_FOR: Duration = Duration::from_secs(90);

/// Quantas medidas seguidas perdendo quadros até baixar a qualidade, e quanto é perder.
const SLOW_TIMES: u32 = 5;
const SLOW_PART: f32 = 0.75;

/// Lembrar de ligar o som na tela é uma dica: some sozinha.
const HINT: Duration = Duration::from_secs(12);

/// Quanto o vídeo pelo servidor do meio do caminho tem que durar pra virar aviso.
const CUT_NOTICE: Duration = Duration::from_secs(5);

/// Quanto tempo pior, a ponto de se notar, até avisar que o vídeo vai com menos qualidade. De um
/// engasgo curto a imagem costuma se refazer antes disto.
const REDUCED_NOTICE: Duration = Duration::from_secs(20);
/// O mesmo, se já foi dito há pouco: só uma queda bem mais longa é novidade.
const REDUCED_AGAIN: Duration = Duration::from_secs(60);
const REDUCED_RECENT: Duration = Duration::from_secs(10 * 60);
/// Quanto tempo boa até o aviso sair: assim ele não pisca com a internet indo e voltando.
const REDUCED_OVER: Duration = Duration::from_secs(10);
/// Por quanto tempo a conta espera quem caiu.
const REDUCED_LOST: Duration = Duration::from_secs(60);

const LOG_EVERY: Duration = Duration::from_secs(10);

/// As alturas vêm umas 10 vezes por segundo. Um buraco maior que isto entre duas não conta como
/// fala: o PC pode ter dormido.
const LEVEL_GAP: Duration = Duration::from_millis(500);

/// Se o canal não soube do seu estado, tenta de novo depois disto.
const PUBLISH_AGAIN: Duration = Duration::from_secs(10);

/// Altura do som, em dB, a partir da qual alguém está falando, e quanto a borda fica acesa
/// depois. É o mesmo ponto da 0.1.3 (0,02 de RMS).
const LOUD: f32 = -34.0;
const LOUD_HOLD: Duration = Duration::from_millis(350);

const SPEAKER_GONE: &str =
    "A saída de som escolhida não está conectada: o som está indo pela padrão do Windows.";
const WINDOW_CLOSED: &str =
    "A janela que você compartilhava fechou, e a galera não vê mais ela. Pra mostrar outra, compartilhe de novo.";

/// Quantas ligações que chegaram antes da lista do canal guardar. Mais que isso não é a galera.
const MAX_EARLY: usize = 32;

impl DeviceError {
    /// Por que a saída de som não abriu, e o que fazer.
    pub fn speaker_text(&self) -> String {
        match self {
            Self::Gone => {
                "Essa saída de som não está mais conectada. Conecte ela de novo ou escolha outra."
                    .into()
            }
            Self::NoDevice => {
                "Nenhuma saída de som encontrada. Conecte um fone ou uma caixa.".into()
            }
            Self::Blocked => "O Windows não deixou usar essa saída de som. Escolha outra.".into(),
            Self::Busy => {
                "Outro programa está usando essa saída de som sozinho. Feche ele e tente de novo."
                    .into()
            }
            Self::ServiceStopped => {
                "O som do Windows parou de funcionar. Reinicie o computador e tente de novo.".into()
            }
            Self::NoAnswer => {
                "Essa saída de som não respondeu. Desconecte e conecte ela de novo.".into()
            }
            Self::Other(why) => format!("Não consegui abrir essa saída de som ({why}). Desconecte e conecte ela de novo, ou escolha outra. Se continuar, exporte o diagnóstico em Ajustes › Sobre."),
        }
    }
}

const CAMERA_PROBLEMS: [ProblemId; 4] = [
    ProblemId::CameraGone,
    ProblemId::CameraTaken,
    ProblemId::CameraBlocked,
    ProblemId::CameraBroke,
];
const SCREEN_PROBLEMS: [ProblemId; 5] = [
    ProblemId::Screen,
    ProblemId::ScreenClosed,
    ProblemId::ScreenStartMinimized,
    ProblemId::ScreenGone,
    ProblemId::ScreenBroke,
];

impl CaptureError {
    /// Por que a câmera não abriu, e o que fazer.
    pub fn cam_text(&self) -> String {
        match self {
            Self::CameraGone => "Não achei a câmera. Confira se ela está conectada, ou escolha outra em Ajustes.".into(),
            Self::CameraBusy => "Outro programa está usando a câmera. Feche ele e tente de novo.".into(),
            Self::CameraBlocked => "O Windows bloqueou a câmera. Abra Configurações › Privacidade e segurança › Câmera e ligue \"Permitir que aplicativos da área de trabalho acessem a câmera\".".into(),
            Self::CameraFormat => "O app não entende a imagem dessa câmera. Escolha outra em Ajustes, e exporte o diagnóstico em Ajustes › Sobre pra gente resolver.".into(),
            Self::NoCodec => "Este PC não conseguiu preparar o vídeo. Atualize o driver da placa de vídeo e reinicie o computador.".into(),
            Self::NoAnswer => "A câmera não respondeu. Desconecte e conecte ela de novo.".into(),
            Self::WindowClosed | Self::MonitorGone | Self::Minimized | Self::Other(_) => {
                let why = match self {
                    Self::Other(why) => format!(" ({why})"),
                    _ => String::new(),
                };
                format!("Não consegui abrir a câmera{why}. Desconecte e conecte ela de novo, ou escolha outra em Ajustes. Se continuar, exporte o diagnóstico em Ajustes › Sobre.")
            }
        }
    }

    /// O aviso da câmera que parou no meio.
    fn cam_problem(&self) -> ProblemId {
        match self {
            Self::CameraGone => ProblemId::CameraGone,
            Self::CameraBusy => ProblemId::CameraTaken,
            Self::CameraBlocked => ProblemId::CameraBlocked,
            _ => ProblemId::CameraBroke,
        }
    }

    /// O aviso da tela que não abriu, ou que parou no meio (`live`).
    fn screen_problem(&self, live: bool) -> ProblemId {
        match self {
            Self::WindowClosed => ProblemId::ScreenClosed,
            Self::MonitorGone => ProblemId::ScreenGone,
            Self::Minimized if !live => ProblemId::ScreenStartMinimized,
            _ if live => ProblemId::ScreenBroke,
            _ => ProblemId::Screen,
        }
    }
}

impl KeyError {
    fn text(&self, key: &str) -> String {
        let mouse = key.starts_with("Mouse");
        let what = if mouse { "o botão" } else { "a tecla" };
        let name = format!("{what} {}", shortcut_label(key));
        match self {
            Self::Taken => format!("Não consegui usar {name} pra falar: outro app já usa. Escolha outra em Ajustes."),
            Self::Unknown => format!("Este PC não tem {name}, que você escolheu pra falar. Escolha outra em Ajustes."),
            Self::NoAnswer => format!("O Windows não respondeu quando pedi {name} pra falar. Escolha outra em Ajustes, ou saia do canal e entre de novo."),
            Self::Other(_) => format!("O Windows não deixou o app usar {name} pra falar, e não disse por quê. Saia do canal e entre de novo, ou escolha outra em Ajustes. Se continuar, exporte o diagnóstico e mande pra quem cuida do app."),
        }
    }
}

impl Silence {
    /// Por que a sua tela vai sem som, e o que fazer. Os outros casos são avisos
    /// (`ProblemId`).
    fn text(self) -> Option<&'static str> {
        match self {
            Self::NotAsked => Some("Sua tela está indo sem som. Pra mandar o som, compartilhe de novo e ligue a opção de áudio na janela em que você escolhe a tela."),
            Self::OwnWindow => Some("Essa janela está indo sem som: o som dela levaria a voz da galera junto. Escolha a janela do jogo ou programa."),
            Self::Stopped => Some("O som da sua tela parou. Pare de compartilhar e comece de novo pra ele voltar."),
            Self::NotSplit | Self::Broken | Self::Leaking => None,
        }
    }

    fn problem(self) -> Option<ProblemId> {
        match self {
            Self::NotSplit => Some(ProblemId::NoSoundSplit),
            Self::Broken => Some(ProblemId::ScreenSoundBroke),
            Self::Leaking => Some(ProblemId::ScreenSoundLeak),
            Self::NotAsked | Self::OwnWindow | Self::Stopped => None,
        }
    }
}

/// A ligação com uma pessoa do canal.
#[derive(Debug, Clone)]
pub struct Link {
    pub state: LinkState,
    pub attempts: u32,
    pub measure: Measure,
    /// Pro "Ver números" de Conexões.
    pub numbers: LinkNumbers,
    /// Quando a última medida chegou.
    measured: Option<Duration>,
    /// Quando subiu ou caiu.
    since: Duration,
    /// Já esteve de pé alguma vez.
    was_up: bool,
    /// O `jambo-core` já falou dela: enquanto ele não soltar, ela continua no canal.
    known: bool,
    /// A lista do canal já contou que ela está nele. Sem isto, não aparece em lugar nenhum.
    pub(crate) listed: bool,
}

impl Link {
    fn new(now: Duration) -> Self {
        Self {
            state: LinkState::Connecting,
            attempts: 0,
            measure: Measure::default(),
            numbers: LinkNumbers::default(),
            measured: None,
            since: now,
            was_up: false,
            known: false,
            listed: false,
        }
    }

    pub fn is_up(&self) -> bool {
        self.state.is_up()
    }

    /// Até quando vale o que a pessoa contou antes de cair.
    fn fresh_until(&self) -> Option<Duration> {
        (self.was_up && !self.is_up()).then(|| self.since + SHORT_DROP)
    }

    fn is_fresh(&self, now: Duration) -> bool {
        self.is_up() || self.fresh_until().is_some_and(|until| now < until)
    }
}

/// A sua câmera ou a sua tela.
#[derive(Debug, Default)]
pub struct Capture {
    /// A que está ligada.
    pub live: Option<Ticket>,
    pub(crate) pending: Option<Opening>,
    health: Health,
}

/// Como vai uma captura.
#[derive(Debug, Clone, Copy, Default)]
struct Health {
    paused: Option<Pause>,
    /// Quem comprime é o processador.
    no_card: bool,
    /// Quanto já se baixou porque este PC não dá conta. Só volta abrindo de novo.
    step: usize,
    /// Quantas medidas seguidas perdendo quadros.
    slow: u32,
}

/// Até onde a imagem vai em cada passo: largura, altura, quadros por segundo e quanto da taxa
/// de 720p a 30, em %. O primeiro também é o teto do processador.
const STEPS: [(u32, u32, u32, u32); 3] = [
    (1280, 720, 30, 100),
    (1280, 720, 15, 60),
    (854, 480, 15, 40),
];

impl Health {
    /// A qualidade escolhida, até onde este PC dá conta.
    fn limit(&self, kind: Video, chosen: VideoPreset) -> Encoding {
        let good = Encoding::from(chosen);
        let step = self.step.max(usize::from(self.no_card));
        let Some((width, height, fps, part)) = step.checked_sub(1).map(|i| STEPS[i]) else {
            return good;
        };
        let full = match kind {
            Video::Cam => Quality::Alta.cam(),
            Video::Screen => Quality::Media.screen(),
        };
        Encoding {
            width: good.width.min(width),
            height: good.height.min(height),
            fps: good.fps.min(fps),
            bitrate: good.bitrate.min(full.max_bitrate / 100 * part),
        }
    }

    /// Desce até um passo que mude alguma coisa.
    fn lower(&mut self, kind: Video, chosen: VideoPreset) {
        let before = self.limit(kind, chosen);
        while self.step < STEPS.len() {
            self.step += 1;
            if self.limit(kind, chosen) != before {
                break;
            }
        }
    }
}

impl Capture {
    /// Por que a imagem está parada, se é algo que passa.
    pub fn paused(&self) -> Option<Pause> {
        self.health.paused
    }

    /// Como vai essa captura, aberta ou ainda abrindo.
    fn health_of(&mut self, ticket: Ticket) -> Option<&mut Health> {
        if self.live == Some(ticket) {
            return Some(&mut self.health);
        }
        let pending = self.pending.as_mut();
        pending
            .filter(|p| p.ticket == ticket)
            .map(|p| &mut p.health)
    }

    pub(crate) fn drop_pending(&mut self) -> Option<Ticket> {
        self.pending.take().map(|p| p.ticket)
    }
}

#[derive(Debug)]
pub(crate) struct Opening {
    pub(crate) ticket: Ticket,
    until: Duration,
    health: Health,
    /// É uma troca pedida em Ajustes, com a câmera já ligada.
    from_settings: bool,
}

/// A escolha do que compartilhar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picker {
    /// `None` enquanto a lista não chega.
    pub sources: Option<Vec<Source>>,
    /// Até quando esperar a lista.
    until: Duration,
}

/// Quando dizer que o vídeo vai com menos qualidade. O tempo ruim soma e o bom desconta: uma
/// internet que vai e volta só avisa se passar a maior parte do tempo ruim.
#[derive(Debug, Default)]
struct Reduced {
    /// Como estava na última conta, e quando foi. `None`: não dava pra saber.
    bad: Option<bool>,
    at: Duration,
    worn: Duration,
    shown: bool,
    /// Quando o último aviso saiu.
    ended: Option<Duration>,
    /// Quem queria o seu vídeo da última vez que a ligação estava de pé.
    wanting: BTreeMap<PeerId, Wanting>,
}

#[derive(Debug, Clone, Copy)]
struct Wanting {
    at: Duration,
    /// Recebia bem menos do que pediu.
    poor: bool,
}

impl Reduced {
    /// Uma conta nova. `plans`: de quem está ligado e quer o vídeo. `linked`: está ligado e já
    /// disse o que quer. `inside`: a pessoa ainda está no canal, e você ainda manda vídeo. Devolve
    /// se é pra estar avisando.
    fn count<'a>(
        &mut self,
        plans: impl Iterator<Item = (&'a PeerId, &'a Plan)>,
        linked: impl Fn(&PeerId) -> bool,
        inside: impl Fn(&PeerId) -> bool,
        now: Duration,
    ) -> bool {
        // Quem está ligado e não aparece em `plans` não quer mais. Quem caiu pode voltar.
        self.wanting
            .retain(|id, last| !linked(id) && inside(id) && now < last.at + REDUCED_LOST);
        let lost_poor = self.wanting.values().any(|last| last.poor);
        let lost = !self.wanting.is_empty();
        let (mut any, mut bad, mut starting) = (false, false, false);
        for (id, plan) in plans {
            // Pelo servidor do meio do caminho o motivo é outro, e o aviso também.
            let poor = plan.visible && plan.cut != Some(CutReason::Relay);
            any = true;
            starting |= poor && plan.starting();
            bad |= poor && !plan.starting();
            self.wanting.insert(id.clone(), Wanting { at: now, poor });
        }
        if !any && !lost {
            self.stop(now);
            return false;
        }
        let unknown = starting || lost_poor || !any;
        self.step((bad || !unknown).then_some(bad), now)
    }

    /// `bad`: `None` se não dá pra saber, e a conta fica parada onde está.
    fn step(&mut self, bad: Option<bool>, now: Duration) -> bool {
        let passed = now.saturating_sub(std::mem::replace(&mut self.at, now));
        let recent = self.ended.is_some_and(|at| now < at + REDUCED_RECENT);
        let most = match (self.shown, recent) {
            (true, _) => REDUCED_OVER,
            (false, true) => REDUCED_AGAIN,
            (false, false) => REDUCED_NOTICE,
        };
        self.worn = match std::mem::replace(&mut self.bad, bad) {
            Some(true) => (self.worn + passed).min(most),
            Some(false) => self.worn.saturating_sub(passed),
            None => self.worn,
        };
        // Só com a imagem ruim agora: o limite pode ter baixado, ou ela acabado de voltar.
        if !self.shown && self.worn >= most && bad == Some(true) {
            (self.shown, self.worn) = (true, REDUCED_OVER);
        } else if self.shown && self.worn.is_zero() {
            self.stop(now);
        }
        self.shown
    }

    /// Sem vídeo indo pra ninguém, não há o que dizer.
    fn stop(&mut self, now: Duration) {
        if std::mem::take(&mut self.shown) {
            self.ended = Some(now);
        }
        (self.bad, self.worn) = (None, Duration::ZERO);
    }
}

/// O que se ouviu de alguém desde a última linha do registro de desempenho. A média de meio
/// segundo na hora da linha não dizia se a pessoa falou nos outros 9.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Talk {
    /// A maior altura, em dB. No seu caso, já com o seu volume, e só do que foi pro ar.
    pub peak: f32,
    /// Quanto tempo falando, pela mesma regra da borda acesa.
    pub time: Duration,
}

/// O que está pendente com cada coisa, mostrado em `Call::error`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum About {
    Mic,
    Ptt,
    Speaker,
    Cam,
}

/// A tecla do apertar pra falar. Fica reservada pro app só enquanto precisa, pra não
/// atrapalhar o resto do Windows.
#[derive(Debug, Default)]
struct Key {
    held: Option<String>,
    /// A ordem que ainda não foi respondida, com o número dela e até quando esperar.
    busy: Option<(Ticket, Duration, KeyOrder)>,
    /// A que não deu pra usar: não insiste nela.
    failed: Option<String>,
    /// Quando conferir de novo se ela segue apertada.
    check_at: Option<Duration>,
}

#[derive(Debug)]
enum KeyOrder {
    Hold(String),
    Release,
}

/// O que já foi pedido lá fora.
#[derive(Debug, Default)]
struct Sent {
    silence: bool,
    transmit: bool,
    tune: Option<MicTune>,
    /// A saída pedida. `None` é fechada, e `Some(None)` é a padrão do Windows.
    speaker: Option<Option<String>>,
    /// A pedida antes dela, que continua se a nova for recusada.
    speaker_before: Option<Option<String>>,
    /// O número do último pedido da saída.
    speaker_ask: u32,
    /// Até quando esperar a resposta dele.
    speaker_until: Option<Duration>,
    told: BTreeMap<PeerId, PeerState>,
    sends: BTreeMap<PeerId, Sends>,
    gains: BTreeMap<(PeerId, SoundOf), f32>,
    cleaned: BTreeMap<PeerId, bool>,
    encode: BTreeMap<Video, (Ticket, Option<Encoding>, Option<Encoding>)>,
    /// Microfone, câmera e tela, como o canal vê.
    media: Media,
    /// O canal não soube do último: quando tentar de novo.
    media_retry: Option<Duration>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Media {
    mic: bool,
    cam: bool,
    screen: bool,
}

/// O núcleo começa com o microfone ligado e o resto desligado.
impl Default for Media {
    fn default() -> Self {
        Self {
            mic: true,
            cam: false,
            screen: false,
        }
    }
}

#[derive(Debug, Default)]
pub struct Call {
    /// Id do canal em que você está.
    pub channel: Option<String>,
    /// O canal em que está entrando.
    pub joining: Option<String>,
    pub deafened: bool,
    pub mic: Mic,
    pub cam: Capture,
    pub screen: Capture,
    pub picker: Option<Picker>,
    /// O que está errado na chamada, numa linha.
    pub error: Option<String>,
    /// Por que a sua tela está sem som, até a pessoa fechar o aviso.
    pub screen_note: Option<&'static str>,
    /// A tecla do apertar pra falar está apertada agora.
    pub ptt_down: bool,
    /// Mais de 3 câmeras no canal: a alta e a fluida viram média.
    pub crowded: bool,
    pub links: BTreeMap<PeerId, Link>,
    /// O que vai pra cada pessoa, e por que vai menos.
    pub plans: BTreeMap<PeerId, Plan>,
    /// Quem está com a borda acesa: faz som ou, no apertar pra falar, segura a tecla.
    pub speaking: BTreeSet<PeerId>,
    /// Quem usa uma versão que não conversa com esta.
    pub old: BTreeSet<PeerId>,

    /// Muda a cada entrada e saída: uma entrada que perdeu a vez não vale mais.
    pub(crate) turn: u64,
    notes: BTreeMap<About, String>,
    note_until: Option<Duration>,
    silence: Option<Silence>,
    key: Key,
    pub(crate) key_answer: Option<Result<(), String>>,
    pub(crate) audience: Audience,
    my_viewing: Vec<PeerId>,
    peers: BTreeMap<PeerId, PeerState>,
    /// O que há de errado com a saída de som.
    speaker_note: Option<String>,
    loud: BTreeMap<PeerId, Duration>,
    /// O que se ouviu de cada um desde a última linha do registro, e quando vieram as últimas
    /// alturas.
    hearing: BTreeMap<PeerId, Talk>,
    heard_at: Option<Duration>,
    /// O mesmo, do trecho que a última linha do registro conta.
    pub talks: BTreeMap<PeerId, Talk>,
    /// Vídeos que chegam, e os que você clicou pra ver com "ver só ao clicar" ligado.
    arriving: BTreeSet<(PeerId, Video)>,
    /// O que cada pessoa diz que manda.
    sending: BTreeMap<PeerId, Sending>,
    /// Vídeos que chegam e este PC não consegue abrir.
    unreadable: BTreeSet<(PeerId, Video)>,
    /// Quem está com o perfil aberto em dois PCs, e até quando isso vale sem outro aviso.
    twice: BTreeMap<PeerId, Duration>,
    watched: BTreeSet<(PeerId, Video)>,
    /// Os que você mandou parar de ver. Vale mais que abrir sozinho.
    stopped: BTreeSet<(PeerId, Video)>,
    here: Option<Here>,
    /// Como cada pessoa do canal estava na última presença dela.
    last_seen: BTreeMap<PeerId, MemberView>,
    budget: Budget,
    /// Desde quando alguém recebe pelo servidor do meio do caminho.
    relay_since: Option<Duration>,
    reduced: Reduced,
    log_at: Option<Duration>,
    sent: Sent,
}

impl Call {
    /// Esquece tudo o que essa pessoa contou e tudo o que já foi pra ela.
    fn forget(&mut self, id: &str) {
        self.links.remove(id);
        self.peers.remove(id);
        self.sending.remove(id);
        self.audience.viewing.remove(id);
        self.sent.told.remove(id);
        self.sent.sends.remove(id);
        self.sent.gains.retain(|(of, _), _| of != id);
        self.sent.cleaned.remove(id);
        self.arriving.retain(|(of, _)| of != id);
        self.unreadable.retain(|(of, _)| of != id);
        self.twice.remove(id);
    }

    /// Ninguém te ouve: por escolha sua, por falta de microfone ou porque o áudio está
    /// desligado.
    pub fn muted(&self) -> bool {
        self.deafened || self.mic.muted()
    }

    /// Chega imagem desse vídeo agora.
    pub fn has_picture(&self, id: &str, kind: Video) -> bool {
        self.arriving.contains(&(id.to_owned(), kind))
    }

    /// Chega imagem desse vídeo, mas este PC não consegue abrir.
    pub fn is_unreadable(&self, id: &str, kind: Video) -> bool {
        self.unreadable.contains(&(id.to_owned(), kind))
    }

    /// Essa pessoa manda o som da tela junto.
    pub fn has_screen_sound(&self, id: &str) -> bool {
        self.sending.get(id).is_some_and(|s| s.screen_sound)
    }

    /// A sua tela está indo com som.
    pub fn my_screen_has_sound(&self) -> bool {
        self.screen.live.is_some() && self.silence.is_none()
    }

    /// Guarda um aviso, ou tira (`None`), e mostra os que restarem.
    pub(crate) fn note(&mut self, about: About, text: Option<String>) {
        if self.notes.get(&about) == text.as_ref() {
            return;
        }
        match text {
            Some(text) => self.notes.insert(about, text),
            None => self.notes.remove(&about),
        };
        let all: Vec<&str> = self.notes.values().map(String::as_str).collect();
        self.error = Some(all.join(" ")).filter(|text| !text.is_empty());
    }
}

impl App {
    /// Você está recebendo esse vídeo? Sempre, menos os que você fechou e, com "ver só ao
    /// clicar", os que não abriu.
    pub fn watching(&self, id: &str, kind: Video) -> bool {
        let video = (id.to_owned(), kind);
        let open = !self.prefs().video_on_click || self.call.watched.contains(&video);
        open && !self.call.stopped.contains(&video)
    }

    /// Você está mandando voz agora (sem mudo e, no apertar pra falar, segurando a tecla).
    pub fn transmitting(&self) -> bool {
        let call = &self.call;
        let open = self.prefs().voice_mode == VoiceMode::Aberto || call.ptt_down;
        call.mic.on && !call.muted() && open
    }

    /// Qualidade que a câmera está usando agora, já com o limite de 3 câmeras.
    pub fn cam_quality_in_use(&self) -> Quality {
        match self.prefs().cam_quality {
            Quality::Alta | Quality::Fluida if self.call.crowded => Quality::Media,
            chosen => chosen,
        }
    }

    /// Quem está vendo a tela de alguém agora, com você no meio.
    pub fn viewers_of(&self, id: &str) -> Vec<&MemberView> {
        let Some(channel) = &self.call.channel else {
            return Vec::new();
        };
        let sees = |m: &MemberView| {
            let viewing = if m.is_me {
                Some(&self.call.my_viewing)
            } else {
                self.call.audience.viewing.get(&m.id)
            };
            m.id != id && viewing.is_some_and(|v| v.iter().any(|of| of == id))
        };
        let inside = self.in_channel(channel).into_iter();
        inside.filter(|m| sees(m)).collect()
    }

    /// Como está a sua ligação com alguém, pra tela Conexões.
    pub fn link_sample(&self, id: &str) -> Option<LinkSample> {
        let link = self.call.links.get(id)?;
        let losses = [link.measure.loss, link.measure.loss_in];
        Some(LinkSample {
            state: link.state,
            attempts: link.attempts,
            secs: self.cx.now.saturating_sub(link.since).as_secs(),
            rtt_ms: link.measure.rtt_ms,
            loss: losses.into_iter().flatten().reduce(f32::max),
            // No mudo não sai nada, e isso não é problema da ligação.
            silent_secs: link.measure.silent_secs.filter(|_| {
                let seen = self.call.last_seen.get(id);
                seen.is_none_or(|m| m.mic)
            }),
        })
    }

    // ——— Entrar e sair ———

    pub(crate) fn join(&mut self, channel: String) {
        if self.call.channel.as_ref() == Some(&channel) || self.call.joining.is_some() {
            return;
        }
        // Confere antes de sair do canal de agora.
        if !self.group.channels.is_empty() && !self.has_channel(&channel) {
            self.call.error = Some("Esse canal não existe mais.".into());
            return;
        }
        self.call.turn += 1;
        // Trocando de canal, o microfone continua aberto.
        if self.call.channel.is_some() {
            self.disconnect();
        }
        self.call.error = None;
        self.call.mic.start(&mut self.cx);
        self.call.joining = Some(channel.clone());
        // Avisa que está calado antes de aparecer no canal.
        self.publish();
        self.node(NodeCmd::Join(channel));
    }

    pub(crate) fn joined(&mut self, channel: String) {
        self.call.joining = None;
        self.call.channel = Some(channel);
        let group = self.prefs().group_sounds;
        let own = self.sound_from(Which::Enter, group).is_some();
        let mut chime = self.chime(Sound::Entered);
        if own {
            chime = chime.map(|wait| self.cx.no_longer(wait));
        }
        self.call.mic.bring(chime);
        self.log_call(LogMoment::Joined);
        self.call.log_at = Some(self.cx.now + LOG_EVERY);
    }

    pub(crate) fn not_joined(&mut self, why: &str) {
        self.call.joining = None;
        self.call.mic.release(None, &mut self.cx);
        self.disconnect();
        self.call.error = Some(format!("Não consegui entrar no canal: {}. Tente de novo. Se continuar, exporte o diagnóstico em Ajustes › Sobre.", why.trim_end_matches('.')));
    }

    /// Sai do canal, ou desiste de uma entrada que ainda não terminou.
    pub(crate) fn leave(&mut self) {
        if self.call.channel.is_none() && self.call.joining.is_none() {
            return;
        }
        self.call.turn += 1;
        self.call.joining = None;
        let chime = match self.call.channel {
            Some(_) => self.chime(Sound::Left),
            None => None,
        };
        self.call.mic.release(chime, &mut self.cx);
        self.disconnect();
    }

    /// Desfaz tudo da chamada, menos o microfone, e avisa o grupo.
    pub(crate) fn disconnect(&mut self) {
        if self.call.log_at.take().is_some() {
            self.log_call(LogMoment::Left);
        }
        self.stop_cam();
        self.stop_screen();
        let call = &mut self.call;
        call.channel = None;
        call.picker = None;
        call.ptt_down = false;
        call.here = None;
        call.notes.clear();
        call.error = None;
        call.links.clear();
        call.peers.clear();
        call.last_seen.clear();
        call.loud.clear();
        call.heard_at = None;
        call.arriving.clear();
        call.sending.clear();
        call.unreadable.clear();
        call.twice.clear();
        call.sent.told.clear();
        call.sent.sends.clear();
        call.sent.gains.clear();
        call.sent.cleaned.clear();
        call.watched.clear();
        call.stopped.clear();
        call.my_viewing.clear();
        call.audience.leave();
        call.budget = Budget::default();
        self.cx.send(Effect::ClearJambos);
        self.node(NodeCmd::Leave);
    }

    /// Aviso de entrada ou saída, se estiver ligado e com o áudio ligado.
    fn chime(&mut self, sound: Sound) -> Option<SoundWait> {
        let prefs = self.prefs();
        let on = prefs.channel_sounds && prefs.channel_volume > 0.0 && !self.call.deafened;
        on.then(|| self.cx.play(sound))
    }

    /// Som curto de resposta a um clique, se estiver ligado e com o áudio ligado.
    pub(crate) fn touch(&mut self, sound: Sound) {
        if self.prefs().touch_sounds && !self.call.deafened {
            self.cx.play(sound);
        }
    }

    fn log_call(&mut self, moment: LogMoment) {
        self.call.talks = std::mem::take(&mut self.call.hearing);
        let state = CallState {
            mic: self.call.mic.on && !self.call.muted(),
            cam: self.call.cam.live.is_some(),
            screen: self.call.screen.live.is_some(),
            voice: self.prefs().voice_mode,
        };
        self.cx.send(Effect::LogCall(moment, state));
    }

    // ——— Botões ———

    /// Com o áudio desligado, liga ele. Sem microfone, tenta abrir de novo.
    pub(crate) fn toggle_mute(&mut self) {
        if self.call.deafened {
            return self.toggle_deafen();
        }
        if !self.call.mic.missing {
            let on = self.call.mic.muted();
            self.touch(if on { Sound::On } else { Sound::Off });
        }
        self.call.mic.click();
    }

    /// Desligar o áudio também desliga o microfone, como no Discord.
    pub(crate) fn toggle_deafen(&mut self) {
        // Desligando, o som vem antes: depois nada mais toca.
        if !self.call.deafened {
            self.touch(Sound::Off);
        }
        self.call.deafened = !self.call.deafened;
        self.touch(Sound::On);
    }

    /// Liga, desliga ou desiste de uma que ainda está abrindo.
    pub(crate) fn toggle_cam(&mut self) {
        if self.call.cam.live.is_some() || self.call.cam.pending.is_some() {
            self.stop_cam();
            self.touch(Sound::Off);
        } else if self.call.channel.is_some() {
            self.call.note(About::Cam, None);
            for id in CAMERA_PROBLEMS {
                self.cx.alerts.solved(id);
            }
            let device = self.prefs().cam_id.clone();
            self.open_cam(device, false);
        }
    }

    pub(crate) fn open_cam(&mut self, device: Option<String>, from_settings: bool) {
        let ticket = self.cx.ticket();
        let preset = self.cam_quality_in_use().cam();
        self.call.cam.pending = Some(Opening {
            ticket,
            until: self.cx.now + CAM_WAIT,
            health: Health::default(),
            from_settings,
        });
        self.cx.send(Effect::OpenCam {
            ticket,
            device,
            preset,
        });
    }

    pub(crate) fn toggle_screen(&mut self) {
        if self.call.screen.live.is_some() || self.call.screen.pending.is_some() {
            self.stop_screen();
            self.touch(Sound::Off);
        } else if self.call.channel.is_some() && self.call.picker.is_none() {
            for id in SCREEN_PROBLEMS {
                self.cx.alerts.solved(id);
            }
            self.call.picker = Some(Picker {
                sources: None,
                until: self.cx.now + PICKER_WAIT,
            });
            self.cx.send(Effect::ListScreens);
        }
    }

    pub(crate) fn screens(&mut self, found: Result<Vec<Source>, String>) {
        let Some(picker) = &mut self.call.picker else {
            return;
        };
        match found {
            Ok(sources) => picker.sources = Some(sources),
            Err(err) => {
                tracing::warn!("listar as telas: {err}");
                self.call.picker = None;
                self.cx.show(ProblemId::Screen);
            }
        }
    }

    pub(crate) fn share_screen(&mut self, source: u64, sound: bool) {
        if self.call.picker.take().is_none() {
            return;
        }
        let ticket = self.cx.ticket();
        let preset = self.prefs().screen_quality.screen();
        self.call.screen.pending = Some(Opening {
            ticket,
            until: self.cx.now + SCREEN_WAIT,
            health: Health::default(),
            from_settings: false,
        });
        self.cx.send(Effect::OpenScreen {
            ticket,
            source,
            sound,
            preset,
        });
    }

    pub(crate) fn capture_opened(&mut self, ticket: Ticket, silence: Option<Silence>) {
        if [self.call.cam.live, self.call.screen.live].contains(&Some(ticket)) {
            return; // Repetido.
        }
        let mine = |c: &mut Capture| c.pending.take_if(|p| p.ticket == ticket);
        if let Some(done) = mine(&mut self.call.cam) {
            // Trocando de câmera, a de antes só fecha agora.
            self.call.cam.health = done.health;
            if let Some(old) = self.call.cam.live.replace(ticket) {
                self.cx.send(Effect::CloseCapture(old));
            }
            if done.from_settings {
                self.cam_applied(Ok(()));
            } else {
                self.touch(Sound::On);
            }
        } else if let Some(done) = mine(&mut self.call.screen) {
            self.call.screen.health = done.health;
            self.call.screen.live = Some(ticket);
            self.touch(Sound::On);
            self.explain(silence);
            self.call.audience.share(true, self.cx.now);
        } else {
            // Saiu do canal enquanto abria: sem isto ela ficaria ligada, sem dono e sem
            // botão pra desligar.
            self.cx.send(Effect::CloseCapture(ticket));
        }
    }

    pub(crate) fn capture_failed(&mut self, ticket: Ticket, error: &CaptureError) {
        let mine = |c: &mut Capture| c.pending.take_if(|p| p.ticket == ticket);
        if let Some(done) = mine(&mut self.call.cam) {
            tracing::warn!("a câmera não abriu: {error:?}");
            let text = error.cam_text();
            // Numa troca, a de antes continua, a não ser que ela também tenha caído.
            if !done.from_settings || self.call.cam.live.is_none() {
                self.call.note(About::Cam, Some(text.clone()));
            }
            if done.from_settings {
                self.cam_applied(Err(text));
            }
        } else if mine(&mut self.call.screen).is_some() {
            tracing::warn!("a tela não abriu: {error:?}");
            self.cx.show(error.screen_problem(false));
        }
    }

    pub(crate) fn capture_lost(&mut self, ticket: Ticket, error: &CaptureError) {
        if self.call.cam.live == Some(ticket) {
            tracing::warn!("a câmera parou: {error:?}");
            self.call.cam.live = None;
            self.cx.send(Effect::CloseCapture(ticket));
            // Trocando de câmera, a nova já está a caminho.
            if self.call.cam.pending.is_none() {
                self.cx.show(error.cam_problem());
            }
        } else if self.call.screen.live == Some(ticket) {
            tracing::warn!("a tela parou: {error:?}");
            self.stop_screen();
            if *error == CaptureError::WindowClosed {
                // Quase sempre foi a própria pessoa: uma linha basta.
                self.call.screen_note = Some(WINDOW_CLOSED);
                self.call.note_until = Some(self.cx.now + HINT);
            } else {
                self.cx.show(error.screen_problem(true));
            }
        } else {
            self.capture_failed(ticket, error); // Parou antes de contar que abriu.
        }
    }

    fn health_of(&mut self, ticket: Ticket) -> Option<&mut Health> {
        let call = &mut self.call;
        let cam = call.cam.health_of(ticket);
        cam.or_else(|| call.screen.health_of(ticket))
    }

    pub(crate) fn capture_paused(&mut self, ticket: Ticket, why: Option<Pause>) {
        if let Some(health) = self.health_of(ticket) {
            health.paused = why;
        }
    }

    pub(crate) fn encoder(&mut self, ticket: Ticket, on_card: bool) {
        if let Some(health) = self.health_of(ticket) {
            health.no_card = !on_card;
        }
    }

    /// Este PC está dando conta dos quadros? Se não, por um tempo, baixa a qualidade.
    pub(crate) fn frames(&mut self, ticket: Ticket, came: f32, sent: f32) {
        let mut encode = self.call.sent.encode.iter();
        let active = encode.find(|(_, (of, ..))| *of == ticket);
        let Some((&kind, &(_, good, light))) = active else {
            return;
        };
        // Sem ninguém recebendo, nada é comprimido.
        let Some(fps) = good.or(light).map(|e| e.fps) else {
            return;
        };
        let chosen = self.chosen(kind);
        let Some(health) = self.health_of(ticket) else {
            return;
        };
        if sent >= came.min(fps as f32) * SLOW_PART {
            health.slow = 0;
            return;
        }
        health.slow += 1;
        if health.slow >= SLOW_TIMES {
            tracing::warn!("{kind:?}: vieram {came} quadros por segundo e saíram {sent}");
            health.slow = 0;
            health.lower(kind, chosen);
        }
    }

    /// A qualidade escolhida, já com o limite de 3 câmeras.
    fn chosen(&self, kind: Video) -> VideoPreset {
        match kind {
            Video::Cam => self.cam_quality_in_use().cam(),
            Video::Screen => self.prefs().screen_quality.screen(),
        }
    }

    pub(crate) fn screen_silenced(&mut self, ticket: Ticket, why: Silence) {
        if self.call.screen.live == Some(ticket) {
            self.explain(Some(why));
        }
    }

    fn stop_cam(&mut self) {
        let cam = std::mem::take(&mut self.call.cam);
        self.close_capture(cam);
    }

    fn stop_screen(&mut self) {
        let screen = std::mem::take(&mut self.call.screen);
        self.close_capture(screen);
        self.explain(None);
        self.call.audience.share(false, self.cx.now);
    }

    fn close_capture(&mut self, capture: Capture) {
        let pending = capture.pending;
        if pending.as_ref().is_some_and(|p| p.from_settings) {
            self.cam_applied(Ok(())); // Sem conferir: vale quando ligar de novo.
        }
        let tickets = [capture.live, pending.map(|p| p.ticket)];
        for ticket in tickets.into_iter().flatten() {
            self.cx.send(Effect::CloseCapture(ticket));
        }
    }

    fn explain(&mut self, silence: Option<Silence>) {
        self.call.silence = silence;
        self.call.screen_note = silence.and_then(Silence::text);
        let hint = silence == Some(Silence::NotAsked);
        self.call.note_until = hint.then(|| self.cx.now + HINT);
        let problem = silence.and_then(Silence::problem);
        for id in [
            ProblemId::NoSoundSplit,
            ProblemId::ScreenSoundBroke,
            ProblemId::ScreenSoundLeak,
            ProblemId::ScreenSoundFaint,
        ] {
            if problem == Some(id) {
                self.cx.show(id);
            } else {
                self.cx.alerts.solved(id);
            }
        }
    }

    pub(crate) fn dismiss_screen_note(&mut self) {
        self.call.screen_note = None;
        self.call.note_until = None;
    }

    pub(crate) fn watch(&mut self, id: PeerId, kind: Video, on: bool) {
        let (to, from) = if on {
            (&mut self.call.watched, &mut self.call.stopped)
        } else {
            (&mut self.call.stopped, &mut self.call.watched)
        };
        let video = (id, kind);
        from.remove(&video);
        to.insert(video);
        self.touch(if on { Sound::Watch } else { Sound::Off });
    }

    // ——— Outras pessoas ———

    pub(crate) fn link(&mut self, id: PeerId, state: LinkState, attempts: u32) {
        let (now, up) = (self.cx.now, state.is_up());
        let call = &mut self.call;
        if !call.links.contains_key(&id) {
            // Já saiu do canal, ou a lista ainda não contou que entrou.
            let early = call.links.values().filter(|l| !l.listed).count();
            if !up || !call.mic.in_call() || early >= MAX_EARLY {
                return;
            }
        }
        let link = call.links.entry(id.clone());
        let link = link.or_insert_with(|| Link::new(now));
        link.known = true;
        link.attempts = if up { 0 } else { attempts };
        let before = std::mem::replace(&mut link.state, state);
        if before.is_up() != up {
            // Caiu e está tentando de novo: a contagem é desde que caiu.
            link.since = now;
            (link.measure, link.measured) = (Measure::default(), None);
            link.numbers = LinkNumbers::default();
        }
        if up && !before.is_up() {
            link.was_up = true;
            // Do outro lado ela começa do zero: precisa saber de tudo outra vez.
            call.sent.told.remove(&id);
            call.sent.sends.remove(&id);
        }
        let bad = LinkState::Failed(LinkFailure::BadData);
        if state == bad && before != bad {
            // O id inteiro identifica a pessoa, e o registro é feito pra ser mandado.
            let end = id.len().saturating_sub(4);
            tracing::warn!("dado estragado de {}", id.get(end..).unwrap_or_default());
            self.cx.show(ProblemId::BadPeer);
        }
    }

    pub(crate) fn link_gone(&mut self, id: &str) {
        self.call.forget(id);
    }

    /// O que segura a sua câmera ou tela pra essa pessoa, com menos qualidade ou parada há uns
    /// segundos. `None`: nada, ou ela não quer ver.
    pub fn limited(&self, id: &str, kind: Video) -> Option<Limit> {
        let capture = match kind {
            Video::Cam => &self.call.cam,
            Video::Screen => &self.call.screen,
        };
        capture.live?;
        let plan = self.call.plans.get(id)?;
        let level = match kind {
            Video::Cam => plan.sends.cam,
            Video::Screen => plan.sends.screen,
        };
        let network = plan.cut.map(|cut| match cut {
            CutReason::Internet => Limit::Internet,
            CutReason::Relay => Limit::Relay,
            CutReason::Held => Limit::Held,
        });
        let chosen = self.chosen(kind);
        let good = capture.health.limit(kind, chosen);
        let less = match level {
            Level::Off => {
                let peer = self.call.peers.get(id)?;
                let wants = match kind {
                    Video::Cam => peer.wants_cam,
                    Video::Screen => peer.wants_screen,
                };
                return network.filter(|_| wants && plan.stopped);
            }
            Level::Light => true,
            Level::Good => {
                let now = self.call.sent.encode.get(&kind).and_then(|e| e.1);
                now.is_some_and(|now| now.bitrate < good.bitrate)
            }
        };
        network
            .filter(|_| less)
            .or((good != Encoding::from(chosen)).then_some(Limit::Processor))
    }

    pub(crate) fn measured(&mut self, id: &str, measure: Measure, mut numbers: LinkNumbers) {
        for video in &mut numbers.outgoing {
            let kind = if video.screen {
                Video::Screen
            } else {
                Video::Cam
            };
            video.limited = self.limited(id, kind);
        }
        // O que não está indo não tem medida: aqui vai só o motivo.
        for (kind, screen) in [(Video::Cam, false), (Video::Screen, true)] {
            let why = self.limited(id, kind);
            if let Some(why) = why.filter(|_| numbers.outgoing.iter().all(|v| v.screen != screen)) {
                numbers.outgoing.push(VideoNumbers::stopped(screen, why));
            }
        }
        if let Some(link) = self.call.links.get_mut(id).filter(|l| l.is_up()) {
            (link.measure, link.numbers) = (measure, numbers);
            link.measured = Some(self.cx.now);
        }
    }

    pub(crate) fn peer(&mut self, id: PeerId, state: PeerState) {
        if self.call.links.get(&id).is_some_and(Link::is_up) {
            let viewing = state.viewing.clone();
            self.call.audience.viewing.insert(id.clone(), viewing);
            self.call.peers.insert(id, state);
        }
    }

    pub(crate) fn sending(&mut self, id: PeerId, sending: Sending) {
        if self.call.links.contains_key(&id) {
            self.call.sending.insert(id, sending);
        }
    }

    pub(crate) fn unreadable(&mut self, id: PeerId, kind: Video, on: bool) {
        if on && self.call.links.contains_key(&id) {
            self.call.unreadable.insert((id, kind));
        } else {
            self.call.unreadable.remove(&(id, kind));
        }
    }

    pub(crate) fn open_twice(&mut self, id: PeerId) {
        if self.call.links.contains_key(&id) {
            self.call.twice.insert(id, self.cx.now + TWICE_FOR);
        }
    }

    pub(crate) fn picture(&mut self, id: PeerId, kind: Video, on: bool) {
        if on && self.call.links.contains_key(&id) {
            self.call.arriving.insert((id, kind));
        } else {
            self.call.arriving.remove(&(id, kind));
        }
    }

    pub(crate) fn levels(&mut self, levels: Vec<(PeerId, f32)>) {
        if self.call.channel.is_none() {
            return;
        }
        let now = self.cx.now;
        let until = now + LOUD_HOLD;
        let since = self.call.heard_at.replace(now).unwrap_or(now);
        let passed = now.saturating_sub(since);
        let passed = if passed > LEVEL_GAP {
            Duration::ZERO
        } else {
            passed
        };
        let prefs = self.prefs();
        // O seu nível vem antes do corte e do volume: aqui se conta o que sai de verdade.
        let (gate, gain) = (prefs.gate(), 20.0 * prefs.mic_volume.log10());
        let on_air = self.transmitting();
        for (id, level) in levels {
            // O que ninguém ouve não conta.
            let level = if id != self.profile.id {
                Some(level)
            } else if on_air && gate.is_none_or(|gate| level >= gate) {
                Some(level + gain)
            } else {
                None
            };
            // Com o volume no zero, ou no silêncio total, não há altura: a conta dá infinito.
            let level = level.filter(|level| level.is_finite());
            let is_loud = level.is_some_and(|level| level > LOUD);
            let talking = is_loud || self.call.loud.get(&id).is_some_and(|until| *until > now);
            if let Some(level) = level {
                let new = Talk {
                    peak: level,
                    time: Duration::ZERO,
                };
                let talk = self.call.hearing.entry(id.clone()).or_insert(new);
                talk.peak = talk.peak.max(level);
                if talking {
                    talk.time += passed;
                }
            }
            if is_loud {
                self.call.loud.insert(id, until);
            }
        }
    }

    /// Quem troca, perde e recupera a saída é o `jambo-media`: aqui só se conta pra pessoa.
    pub(crate) fn speaker(&mut self, event: DeviceEvent) {
        if self.call.sent.speaker.is_none() {
            return; // Já pedi pra fechar.
        }
        let now = self.call.sent.speaker_ask;
        if let DeviceEvent::Opened { ask, .. }
        | DeviceEvent::Refused { ask, .. }
        | DeviceEvent::Missing { ask, .. } = &event
        {
            self.call.sent.speaker_until.take_if(|_| *ask == now);
        }
        match event {
            DeviceEvent::Opened { ask, by, .. } => {
                self.cx.alerts.solved(ProblemId::Speaker);
                self.cx.alerts.solved(ProblemId::SpeakerNone);
                match by {
                    OpenedBy::Fallback => self.call.speaker_note = Some(SPEAKER_GONE.into()),
                    // Continua sem a escolhida, se era o caso.
                    OpenedBy::DefaultMoved => {}
                    OpenedBy::Asked | OpenedBy::Back | OpenedBy::Recovered => {
                        self.call.speaker_note = None;
                    }
                }
                if ask == now {
                    self.speaker_applied(match by {
                        OpenedBy::Fallback => Err(DeviceError::Gone.speaker_text()),
                        _ => Ok(()),
                    });
                }
            }
            DeviceEvent::Refused { ask, error, .. } => {
                tracing::warn!("a saída de som não trocou: {error:?}");
                if ask == now && self.panel.speaker.is_some() {
                    // A de antes continua valendo lá.
                    let before = self.call.sent.speaker_before.take();
                    self.call.sent.speaker = before.or(self.call.sent.speaker.take());
                    self.speaker_applied(Err(error.speaker_text()));
                } else {
                    self.cx.show(ProblemId::Speaker);
                }
            }
            DeviceEvent::Missing { ask, error } => {
                tracing::warn!("nenhuma saída de som abriu: {error:?}");
                let why = error.speaker_text();
                self.call.speaker_note = Some(format!("Você não está ouvindo ninguém. {why}"));
                self.cx.show(ProblemId::SpeakerNone);
                if ask == now {
                    self.speaker_applied(Err(why));
                }
            }
            DeviceEvent::Lost { name, error, .. } => {
                tracing::warn!("a saída {name} caiu: {error:?}");
            }
            DeviceEvent::Blind => self.cx.show(ProblemId::SpeakerWatch),
        }
    }

    pub(crate) fn key(&mut self, down: bool) {
        self.call.ptt_down = down && self.call.key.held.is_some() && self.call.channel.is_some();
    }

    pub(crate) fn key_held(&mut self, ticket: Ticket, result: Result<(), KeyError>) {
        let mine = |(of, _, order): &mut (Ticket, Duration, KeyOrder)| {
            *of == ticket && matches!(order, KeyOrder::Hold(_))
        };
        let Some((.., KeyOrder::Hold(key))) = self.call.key.busy.take_if(mine) else {
            return;
        };
        match result {
            Ok(()) => {
                self.call.key.held = Some(key);
                self.call.key_answer = Some(Ok(()));
            }
            Err(error) => self.key_refused(key, &error),
        }
    }

    fn key_refused(&mut self, key: String, error: &KeyError) {
        tracing::warn!("a tecla {key} não ficou com o app: {error:?}");
        self.call.key_answer = Some(Err(error.text(&key)));
        self.call.key.failed = Some(key);
        if *error == KeyError::NoAnswer {
            self.release_key(); // Ela ainda pode ter ficado com o app.
        }
    }

    pub(crate) fn key_released(&mut self, ticket: Ticket, result: Result<(), String>) {
        let mine = |(of, _, order): &mut (Ticket, Duration, KeyOrder)| {
            *of == ticket && matches!(order, KeyOrder::Release)
        };
        if self.call.key.busy.take_if(mine).is_some() {
            self.cx.outcome(ProblemId::PttStuck, result);
        }
    }

    fn release_key(&mut self) {
        let ticket = self.cx.ticket();
        self.call.key.busy = Some((ticket, self.cx.now + KEY_WAIT, KeyOrder::Release));
        self.cx.send(Effect::ReleaseKey(ticket));
    }

    /// O Windows não respondeu a tempo.
    fn late_key(&mut self) {
        let now = self.cx.now;
        let late = self.call.key.busy.take_if(|(_, until, _)| *until <= now);
        let Some((.., order)) = late else {
            return;
        };
        match order {
            KeyOrder::Release => {
                let result = Err("não respondeu".into());
                self.cx.outcome(ProblemId::PttStuck, result);
            }
            KeyOrder::Hold(key) => self.key_refused(key, &KeyError::NoAnswer),
        }
    }

    /// Mudou a tecla ou o modo em Ajustes: a que não deu antes merece outra chance.
    /// Devolve se há resposta pra esperar.
    pub(crate) fn retry_key(&mut self) -> bool {
        self.call.key.failed = None;
        self.call.note(About::Ptt, None);
        self.wanted_key()
            .is_some_and(|key| self.call.key.held.as_ref() != Some(&key))
    }

    fn wanted_key(&self) -> Option<String> {
        let on = self.call.channel.is_some() && self.prefs().voice_mode == VoiceMode::Apertar;
        on.then(|| self.prefs().ptt_key.clone())
    }

    // ——— Acertar o que está lá fora com o estado de agora ———

    pub(crate) fn settle_call(&mut self) {
        self.settle_panel(); // O microfone recém-escolhido já vale pro passo seguinte.
        self.call.mic.step(&mut self.cx);
        self.reconcile();
        self.settle_captures();
        self.settle_key();
        self.settle_panel();
        self.settle_notes();
        self.settle_people();
        self.settle_videos();
        self.settle_sound();
        self.publish();
        let now = self.cx.now;
        if self.call.log_at.is_some_and(|at| at <= now) {
            self.log_call(LogMoment::Measure);
            self.call.log_at = Some(now + LOG_EVERY);
        }
    }

    /// Confere quem está no canal. Quem sumiu da presença com a voz de pé continua
    /// (`here.rs`).
    fn reconcile(&mut self) {
        let now = self.cx.now;
        // Canal apagado por alguém: sai dele.
        let gone = |c: &String| !self.group.channels.is_empty() && !self.has_channel(c);
        if self.call.channel.as_ref().is_some_and(gone) {
            self.leave();
        }
        let Some(channel) = self.call.channel.clone() else {
            self.members = self.announced.clone();
            return;
        };

        let before = self.call.here.take();
        // Quem decide quando soltar é o `jambo-core` (`Event::LinkGone`).
        let holds = |id: &str| self.call.links.get(id).is_some_and(|link| link.known);
        let here = who_is_here(&self.announced, &channel, before.as_ref(), holds);
        self.call.last_seen.retain(|id, _| here.ids.contains(id));
        for m in &self.announced {
            if here.ids.contains(&m.id) && !here.held.contains(&m.id) {
                self.call.last_seen.insert(m.id.clone(), m.clone());
            }
        }
        // A presença do segurado parou no tempo, então a câmera e a tela valem pelo que ele
        // conta pela ligação. O microfone não dá pra saber: ligado não mostra sinal nenhum.
        let held: BTreeMap<_, _> = here
            .held
            .iter()
            .filter_map(|id| {
                let seen = self.call.last_seen.get(id)?;
                let sending = self.call.sending.get(id);
                let member = MemberView {
                    mic: true,
                    cam: sending.map_or(seen.cam, |s| s.cam),
                    screen: sending.map_or(seen.screen, |s| s.screen),
                    ..seen.clone()
                };
                Some((id.clone(), member))
            })
            .collect();
        self.members = with_held(&self.announced, &held);

        if let Some(before) = before {
            // Um aviso de cada tipo, mesmo se várias pessoas mudarem juntas.
            if here.ids.difference(&before.ids).next().is_some() {
                self.chime(Sound::Entered);
            }
            let left = before.ids.difference(&here.ids).next().is_some();
            if left && self.chime(Sound::Left).is_some() {
                self.call.audience.give_way();
            }
        }
        self.call.here = Some(here);

        // Quem desligou o vídeo sai das listas: se ligar de novo, começa do zero.
        let inside = self.in_channel(&channel);
        let live: BTreeSet<_> = inside
            .iter()
            .flat_map(|m| {
                let cam = m.cam.then(|| (m.id.clone(), Video::Cam));
                let screen = m.screen.then(|| (m.id.clone(), Video::Screen));
                cam.into_iter().chain(screen)
            })
            .collect();
        let crowded = inside.iter().filter(|m| m.cam).count() > MAX_HD_CAMS;
        self.call.watched.retain(|video| live.contains(video));
        self.call.stopped.retain(|video| live.contains(video));
        self.call.crowded = crowded;

        let looking = self.call.audience.looking(now);
        let watched = |m: &&&MemberView| {
            looking && !m.is_me && m.screen && self.watching(&m.id, Video::Screen)
        };
        let inside = self.in_channel(&channel);
        self.call.my_viewing = inside
            .iter()
            .filter(watched)
            .map(|m| m.id.clone())
            .collect();

        let screens = live.into_iter().filter(|(_, kind)| *kind == Video::Screen);
        let screens: BTreeSet<_> = screens.map(|(id, _)| id).collect();
        let call = &mut self.call;
        let here = call
            .here
            .as_ref()
            .map(|h| h.ids.clone())
            .unwrap_or_default();
        let picture = |id: &str| call.arriving.contains(&(id.to_owned(), Video::Screen));
        let viewing = &call.my_viewing;
        let over = call.audience.ended(viewing, picture, &screens, &here, now);
        // A sua já toca o som de ligar.
        let me = &self.profile.id;
        let others = |all: BTreeSet<PeerId>| all.into_iter().filter(|id| id != me).collect();
        let started = (call.audience).started(others(screens), others(here), now);
        // Juntas, uma cortaria a outra: a que começou é a novidade.
        if let Some(sound) = started.or(over) {
            self.touch(sound);
        }

        let viewers = self.viewers_of(&self.profile.id);
        let viewers = viewers.into_iter().map(|m| m.id.clone()).collect();
        let none = BTreeSet::new();
        let here = self.call.here.as_ref().map_or(&none, |h| &h.ids);
        if let Some(sound) = self.call.audience.count(viewers, here, now) {
            self.touch(sound);
        }
    }

    fn settle_captures(&mut self) {
        let now = self.cx.now;
        let late = [&self.call.cam, &self.call.screen].map(|capture| {
            let late = capture.pending.as_ref().filter(|p| p.until <= now);
            late.map(|p| p.ticket)
        });
        for ticket in late.into_iter().flatten() {
            self.cx.send(Effect::CloseCapture(ticket));
            self.capture_failed(ticket, &CaptureError::NoAnswer);
        }
        let waiting = self.call.picker.as_ref().filter(|p| p.sources.is_none());
        if waiting.is_some_and(|p| p.until <= now) {
            self.screens(Err("não respondeu".into()));
        }
        for capture in [&mut self.call.cam, &mut self.call.screen] {
            if capture.live.is_none() {
                capture.health = Health::default();
            }
        }
        let paused = self.call.screen.paused();
        self.cx
            .tell(ProblemId::ScreenMinimized, paused == Some(Pause::Minimized));
        self.cx.tell(
            ProblemId::ScreenExclusive,
            paused == Some(Pause::ExclusiveGame),
        );
        self.cx
            .tell(ProblemId::ScreenBlocked, paused == Some(Pause::Blocked));
        if self.call.note_until.is_some_and(|until| until <= now) {
            self.dismiss_screen_note();
        }
    }

    fn settle_key(&mut self) {
        self.late_key();
        let now = self.cx.now;
        let wanted = self.wanted_key();
        let key = &mut self.call.key;
        if wanted.is_none() {
            key.failed = None;
        }
        if key.held != wanted || wanted.is_none() {
            self.call.ptt_down = false;
        }
        if self.call.ptt_down {
            let at = *key.check_at.get_or_insert(now + KEY_CHECK);
            if at <= now {
                key.check_at = Some(now + KEY_CHECK);
                self.cx.send(Effect::CheckKey);
            }
        } else {
            key.check_at = None;
        }
        if key.busy.is_some() || key.held == wanted {
            return;
        }
        if key.held.take().is_some() {
            self.release_key();
        } else if let Some(key) = wanted.filter(|w| key.failed.as_ref() != Some(w)) {
            let ticket = self.cx.ticket();
            let order = KeyOrder::Hold(key.clone());
            self.call.key.busy = Some((ticket, now + KEY_WAIT, order));
            self.cx.send(Effect::HoldKey { ticket, key });
        }
    }

    fn settle_notes(&mut self) {
        if self.call.channel.is_none() {
            self.call.key_answer = None;
            return;
        }
        let mic = self.call.mic.note.clone();
        self.call.note(About::Mic, mic);
        let speaker = self.call.speaker_note.clone();
        self.call.note(About::Speaker, speaker);
        if let Some(answer) = self.call.key_answer.take() {
            self.call.note(About::Ptt, answer.err());
        }
    }

    fn settle_people(&mut self) {
        let now = self.cx.now;
        let here = self.call.here.as_ref().map(|h| h.ids.clone());
        let here = here.unwrap_or_default();
        let call = &mut self.call;
        for id in &here {
            let link = call.links.entry(id.clone());
            link.or_insert_with(|| Link::new(now)).listed = true;
        }
        let left = call.links.iter();
        let left = left.filter(|(id, link)| link.listed && !here.contains(*id));
        for id in left.map(|(id, _)| id.clone()).collect::<Vec<_>>() {
            call.forget(&id);
        }
        let old = call.links.iter();
        let old = old.filter(|(_, l)| l.listed && l.state == LinkState::NeedsUpdate);
        call.old = old.map(|(id, _)| id.clone()).collect();
        let links = &call.links;
        // Uma caída curta não apaga o que a pessoa contou.
        let fresh = |id: &PeerId| links.get(id).is_some_and(|link| link.is_fresh(now));
        call.peers.retain(|id, _| fresh(id));
        call.sending.retain(|id, _| fresh(id));
        call.audience.viewing.retain(|id, _| fresh(id));
        call.loud.retain(|_, until| *until > now);
        let unreadable = call.unreadable.iter().any(|(id, _)| here.contains(id));
        call.twice.retain(|_, until| *until > now);
        let twice = call.twice.keys().any(|id| here.contains(id));
        // Quem recusou esta ligação já fala com o outro PC que tem o meu perfil.
        let elsewhere = LinkState::Failed(LinkFailure::OpenElsewhere);
        let mut listed = call.links.values().filter(|l| l.listed);
        let me_twice = listed.any(|l| l.state == elsewhere);
        let mut listed = call.links.values().filter(|l| l.listed);
        let mine_is_old = listed.any(|l| l.state == LinkState::MineIsOld);
        let old = !call.old.is_empty();
        self.cx.tell(ProblemId::OldVersion, old);
        self.cx.tell(ProblemId::MyOldVersion, mine_is_old);
        self.cx.tell(ProblemId::PictureUnreadable, unreadable);
        self.cx.tell(ProblemId::OpenTwice, twice);
        self.cx.tell(ProblemId::SelfTwice, me_twice);

        let talking = self.prefs().voice_mode == VoiceMode::Apertar && self.transmitting();
        let me = &self.profile.id;
        let holding = |id: &PeerId| self.call.peers.get(id).is_some_and(|p| p.talking);
        let mut speaking: BTreeSet<PeerId> = self.call.loud.keys().cloned().collect();
        speaking.retain(|id| id == me || here.contains(id));
        speaking.extend(here.iter().filter(|id| holding(id)).cloned());
        if talking {
            speaking.insert(me.clone());
        }
        self.call.speaking = speaking;

        for to in here {
            if !self.call.links.get(&to).is_some_and(Link::is_up) {
                continue;
            }
            let state = PeerState {
                talking,
                viewing: self.call.my_viewing.clone(),
                wants_cam: self.watching(&to, Video::Cam),
                wants_screen: self.watching(&to, Video::Screen),
            };
            if self.call.sent.told.get(&to) != Some(&state) {
                self.call.sent.told.insert(to.clone(), state.clone());
                self.cx.send(Effect::Tell { to, state });
            }
        }

        // Aqui entra também quem ainda não está na lista: a voz dele já pode estar chegando.
        for id in self.call.links.keys().cloned().collect::<Vec<_>>() {
            let on = self.cx.saved.cleaned.contains(&id);
            // Vem desligado: só conta se for pra mudar.
            if self
                .call
                .sent
                .cleaned
                .insert(id.clone(), on)
                .unwrap_or(false)
                != on
            {
                let id = id.clone();
                self.cx.send(Effect::Clean { id, on });
            }
            let voice = self.cx.saved.volume_of(&id);
            // "Parar de ver" cala já, sem esperar o outro lado parar de mandar.
            let screen = if self.watching(&id, Video::Screen) {
                self.cx.saved.live_volume_of(&id)
            } else {
                0.0
            };
            for (of, gain) in [(SoundOf::Voice, voice), (SoundOf::Screen, screen)] {
                let key = (id.clone(), of);
                if self.call.sent.gains.insert(key, gain) != Some(gain) {
                    let id = id.clone();
                    self.cx.send(Effect::Gain { id, of, gain });
                }
            }
        }
    }

    fn settle_videos(&mut self) {
        let now = self.cx.now;
        let chosen = [Video::Cam, Video::Screen].map(|kind| self.chosen(kind));
        let captures = [&self.call.cam, &self.call.screen];
        let cam = captures[0].health.limit(Video::Cam, chosen[0]);
        let screen = captures[1].health.limit(Video::Screen, chosen[1]);
        let live = captures.map(|capture| capture.live);
        let slow = captures
            .iter()
            .any(|c| c.live.is_some() && c.health.step > 0);
        let less = [cam, screen].into_iter().zip(chosen).zip(captures);
        let no_card = less
            .filter(|((now, chosen), c)| c.live.is_some() && *now != Encoding::from(*chosen))
            .any(|(_, c)| c.health.no_card && c.health.step == 0);
        self.cx.tell(ProblemId::VideoSlow, slow);
        self.cx.tell(ProblemId::VideoNoCard, no_card);

        let sound = self.call.my_screen_has_sound();
        let ask = |id: &PeerId, link: &Link| {
            let none = PeerState::default();
            let peer = self.call.peers.get(id).unwrap_or(&none);
            Ask {
                cam: live[0].filter(|_| peer.wants_cam).map(|_| cam),
                screen: live[1].filter(|_| peer.wants_screen).map(|_| screen),
                screen_sound: sound && peer.wants_screen,
                relayed: link.state == LinkState::Relayed,
            }
        };
        let up = self.call.links.iter().filter(|(_, link)| link.is_up());
        let (listed, early): (Vec<_>, Vec<_>) = up.partition(|(_, link)| link.listed);
        let asks: Asks = listed
            .into_iter()
            .map(|(id, link)| (id.clone(), (ask(id, link), link.measure, link.measured)))
            .collect();
        let early: Vec<PeerId> = early.into_iter().map(|(id, _)| id.clone()).collect();
        let plans = self.call.budget.plan(&asks, now);

        for (kind, live, good) in [(Video::Cam, live[0], cam), (Video::Screen, live[1], screen)] {
            let Some(ticket) = live else {
                // Fechar a captura já desligou as compressões dela.
                self.call.sent.encode.remove(&kind);
                continue;
            };
            let (good, light) = self.call.budget.encodings(kind, good);
            let encode = (ticket, good, light);
            let before = self.call.sent.encode.insert(kind, encode);
            if before.unwrap_or((ticket, None, None)) != encode {
                self.cx.send(Effect::Encode {
                    ticket,
                    kind,
                    good,
                    light,
                });
            }
        }

        // Quem ainda não está na lista só recebe a voz.
        let early = early.into_iter().map(|id| (id, Sends::default()));
        let listed = plans.iter().map(|(id, plan)| (id.clone(), plan.sends));
        for (to, sends) in listed.chain(early) {
            let before = self.call.sent.sends.insert(to.clone(), sends);
            // O primeiro de cada ligação sai sempre: no `jambo-core`, o vídeo começa ligado.
            if before != Some(sends) {
                self.cx.send(Effect::Send { to, sends });
            }
        }
        let wants = |(ask, ..): &(Ask, _, _)| ask.cam.or(ask.screen).is_some();
        let wanted = plans
            .iter()
            .filter(|(id, _)| asks.get(*id).is_some_and(wants));
        let live = live.iter().any(Option::is_some);
        let here = self.call.here.as_ref();
        let inside = |id: &PeerId| live && here.is_some_and(|here| here.ids.contains(id));
        // Quem acabou de voltar ainda não disse o que quer.
        let linked = |id: &PeerId| asks.contains_key(id) && self.call.peers.contains_key(id);
        let reduced = self.call.reduced.count(wanted, linked, inside, now);
        self.tell_cuts(&plans, reduced);
        self.call.plans = plans;
    }

    /// Avisa que alguém recebe menos vídeo, se dá pra notar e durar. Um aviso só: o pior.
    fn tell_cuts(&mut self, plans: &BTreeMap<PeerId, Plan>, reduced: bool) {
        let now = self.cx.now;
        let is_held = |plan: &Plan| plan.cut == Some(CutReason::Held);
        let held = plans.values().any(|plan| plan.stopped && is_held(plan));
        let stopped = plans.values().any(|plan| plan.stopped && !is_held(plan));
        // Pelo servidor vai a leve, mesmo que a internet também tenha piorado um pouco.
        let relayed = |id: &PeerId| {
            let link = self.call.links.get(id);
            link.is_some_and(|link| link.state == LinkState::Relayed)
        };
        let relay = plans.iter().any(|(id, p)| p.cut.is_some() && relayed(id));
        let since = self.call.relay_since.unwrap_or(now);
        self.call.relay_since = relay.then_some(since);
        let relay = relay && now >= since + CUT_NOTICE;

        // Do pior pro mais leve. O que parou já esperou o tempo dele.
        let order = [
            (ProblemId::VideoStopped, stopped),
            (ProblemId::VideoHeld, held),
            (ProblemId::VideoReduced, reduced),
            (ProblemId::VideoRelay, relay),
        ];
        let worst = order.iter().position(|(_, on)| *on);
        // Primeiro tira os outros.
        for (i, (id, _)) in order.iter().enumerate() {
            if Some(i) != worst {
                self.cx.tell(*id, false);
            }
        }
        if let Some(i) = worst {
            self.cx.tell(order[i].0, true);
        }
    }

    fn settle_sound(&mut self) {
        let now = self.cx.now;
        let (sent, deafened) = (&mut self.call.sent, self.call.deafened);
        if sent.silence != deafened {
            sent.silence = deafened;
            // Calar passa na frente; soltar é depois dos volumes.
            let at = if deafened { 0 } else { self.cx.out.len() };
            self.cx.out.insert(at, Effect::Silence(deafened));
        }
        if self
            .call
            .sent
            .speaker_until
            .is_some_and(|until| until <= now)
        {
            let (ask, error) = (self.call.sent.speaker_ask, DeviceError::NoAnswer);
            // Numa troca, a de antes continua.
            self.speaker(if self.call.sent.speaker_before.is_some() {
                let by = OpenedBy::Asked;
                DeviceEvent::Refused { ask, by, error }
            } else {
                DeviceEvent::Missing { ask, error }
            });
        }
        let tune = self.prefs().mic_tune();
        if self.call.mic.in_call() && self.call.sent.tune != Some(tune) {
            self.call.sent.tune = Some(tune);
            self.cx.send(Effect::TuneMic(tune));
        }
        let sounding = self.call.mic.sounding();
        // A escolhida em Ajustes já é pedida, mas só fica valendo se abrir.
        let picked = self.panel.speaker.as_ref();
        let speaker = sounding.then(|| picked.unwrap_or(&self.prefs().speaker_id).clone());
        if self.call.sent.speaker != speaker {
            let sent = &mut self.call.sent;
            sent.speaker_ask += 1;
            let ask = sent.speaker_ask;
            sent.speaker_before = std::mem::replace(&mut sent.speaker, speaker.clone());
            sent.speaker_until = speaker.as_ref().map(|_| now + DEVICE_WAIT);
            let effect = match speaker {
                Some(device) => Effect::OpenSpeaker { ask, device },
                None => {
                    // A próxima chamada diz tudo de novo.
                    sent.tune = None;
                    self.call.speaker_note = None;
                    self.cx.alerts.solved(ProblemId::SpeakerNone);
                    Effect::CloseSpeaker { ask }
                }
            };
            self.cx.send(effect);
        }
        let transmit = self.transmitting();
        let opens = |e: &Effect| matches!(e, Effect::OpenMic { .. });
        if self.cx.out.iter().any(opens) {
            // Quem abre precisa saber antes se a voz pode sair.
            let already = transmit && self.call.sent.transmit;
            self.cx.out.insert(0, Effect::Transmit(already));
            self.call.sent.transmit = already;
        }
        if self.call.sent.transmit != transmit {
            self.call.sent.transmit = transmit;
            // Calar passa na frente de tudo; soltar é a última coisa.
            if !transmit {
                self.cx.out.insert(0, Effect::Transmit(false));
                return;
            }
            if self.call.mic.resume() {
                self.cx.send(Effect::ResumeMic);
            }
            self.cx.send(Effect::Transmit(true));
        }
    }

    /// Conta pro canal se o microfone, a câmera e a tela estão ligados.
    fn publish(&mut self) {
        let call = &self.call;
        let mic = !call.muted() && (call.mic.on || !call.mic.in_call());
        let (cam, screen) = (call.cam.live.is_some(), call.screen.live.is_some());
        let media = Media { mic, cam, screen };
        let again = call.sent.media_retry.is_some_and(|at| at <= self.cx.now);
        if call.sent.media == media && !again {
            return;
        }
        self.call.sent.media = media;
        self.call.sent.media_retry = None;
        self.node(NodeCmd::Media { mic, cam, screen });
    }

    /// O núcleo ligou agora: ele ainda não sabe de nada.
    pub(crate) fn publish_again(&mut self) {
        (self.call.sent.media, self.call.sent.media_retry) = (Media::default(), None);
    }

    pub(crate) fn published(&mut self, result: Result<(), String>) {
        if result.is_err() {
            self.call.sent.media_retry = Some(self.cx.now + PUBLISH_AGAIN);
        }
        self.cx.outcome(ProblemId::StateUnsent, result);
    }

    /// Quando as regras precisam ser chamadas de novo.
    pub(crate) fn call_wakes(&self) -> Vec<Duration> {
        let call = &self.call;
        let mut wakes: Vec<Duration> = call.mic.wakes().chain(call.audience.wakes()).collect();
        let pending = [&call.cam, &call.screen].map(|c| c.pending.as_ref().map(|p| p.until));
        wakes.extend(pending.into_iter().flatten());
        let picker = call.picker.as_ref().filter(|p| p.sources.is_none());
        wakes.extend(picker.map(|p| p.until));
        wakes.extend(call.key.busy.as_ref().map(|(_, until, _)| *until));
        wakes.extend(call.key.check_at);
        wakes.extend(call.sent.speaker_until);
        wakes.extend(call.links.values().filter_map(Link::fresh_until));
        wakes.extend(call.loud.values());
        wakes.extend(call.twice.values());
        wakes.extend(call.relay_since.map(|since| since + CUT_NOTICE));
        wakes.extend(call.note_until);
        wakes.extend(call.log_at);
        wakes.extend(call.sent.media_retry);
        if call.cam.live.is_some() || call.screen.live.is_some() {
            // Quanto mandar também muda com o tempo (`budget.rs`).
            wakes.push(self.cx.now + Duration::from_secs(1));
        }
        wakes
    }
}

#[cfg(test)]
impl Call {
    pub(crate) fn here_is_empty(&self) -> bool {
        self.here.is_none() && self.links.is_empty() && self.last_seen.is_empty()
    }
}
