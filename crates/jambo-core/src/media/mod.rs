//! A mídia entre os PCs: voz, câmera, tela e som da tela, direto pelo iroh.
//!
//! Aqui passam bytes já comprimidos. Este módulo não conhece aparelho, Opus nem H.264: ele
//! abre a conexão com quem está no mesmo canal, leva os pacotes e conta como ela está.
//!
//! - **Voz e som da tela** vão em datagramas: o que se perde não volta, e o velho sai da fila.
//! - **Câmera e tela** vão em streams, um por grupo (um quadro-chave e os que dependem dele).
//!   Atrasou demais, o grupo é abandonado e a imagem volta no próximo quadro-chave.
//! - **Uma trilha de controle** por conexão leva o resto, em ordem e sem perder nada.
//!
//! Quem decide quanto mandar é o app: aqui a banda, o atraso, a perda e o caminho de cada
//! pessoa são medidos, e cada uma recebe a versão (boa ou leve) que o app escolher.
//!
//! Só existe conexão com quem a presença diz que está no mesmo canal, e a chave dela é a da
//! conexão. Quem liga é o id menor; o outro só tenta se ele demorar.
//!
//! `packet`, `control`, `meter`, `queue` e `video` são lógica pura. `hub` cuida de com quem
//! falar, `link`, de uma conexão de pé, e `side`, da porta nova de quem não vai direto.

mod control;
mod hub;
mod link;
mod meter;
mod packet;
mod queue;
#[cfg(test)]
mod relay_sim;
mod side;
#[cfg(test)]
mod sim;
#[cfg(test)]
mod tests;
mod trial;
mod video;

use std::{sync::Arc, time::Duration};

use bytes::Bytes;
use iroh::endpoint::QuicTransportConfig;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::mpsc;

use self::hub::Shared;
pub(crate) use self::{hub::Timing, side::Opener};

/// O nome deste protocolo no iroh. Quem está numa versão sem ele recusa a conexão.
pub(crate) const ALPN: &[u8] = b"jambo/media/1";

/// Versão da mídia, anunciada no grupo. Quando o [`ALPN`] mudar, este número sobe junto: é ele
/// que diz, a quem for recusado, qual dos dois precisa atualizar.
pub(crate) const VERSION: u32 = 1;

/// Maior pacote de som.
pub const MAX_SOUND_BYTES: usize = 1_000;
/// Maior quadro de vídeo comprimido.
pub const MAX_FRAME_BYTES: usize = 2 * 1024 * 1024;
/// Maior mensagem de controle.
const MAX_CONTROL_BYTES: usize = 4 * 1024;
/// Mensagens de controle aceitas por segundo.
const MAX_CONTROL_PER_SEC: u32 = 50;
/// Streams de vídeo abertos por pessoa.
const MAX_STREAMS: u32 = 8;
/// Conexões esperando a presença confirmar a pessoa.
const MAX_WAITING: usize = 16;
/// Telas que uma pessoa pode dizer que está vendo.
pub const MAX_VIEWING: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SoundTrack {
    Voice,
    /// O som que acompanha a tela.
    Screen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VideoTrack {
    Camera,
    Screen,
}

/// Qualquer uma das quatro, pra ligar e desligar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Track {
    Sound(SoundTrack),
    Video(VideoTrack),
}

/// As duas versões de um vídeo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Layer {
    /// Na qualidade escolhida.
    Good,
    /// 480p, pra quem tem internet fraca ou está pelo intermediário.
    Light,
}

/// Um quadro comprimido saindo daqui.
#[derive(Debug, Clone)]
pub struct OutFrame {
    /// Hora da captura, em microssegundos.
    pub time_us: u64,
    /// Quadro-chave: dá pra começar por ele.
    pub key: bool,
    pub data: Bytes,
}

/// Um pacote de som já comprimido, pronto pra sair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutSound<'a> {
    /// Hora da captura, em microssegundos.
    pub time_us: u64,
    /// Volume medido, em dB: 0 é o máximo. Vai de 1 em 1 dB, até -127.
    pub level_db: f32,
    /// Depois deste vem uma pausa: quem ouve não tem o que disfarçar.
    pub last: bool,
    pub data: &'a [u8],
}

/// Um pacote de som que chegou.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundPacket {
    pub who: Arc<str>,
    pub track: SoundTrack,
    /// Muda quando a trilha é ligada de novo ou a conexão é outra: a sequência recomeça.
    pub epoch: u16,
    /// Sobe de 1 em 1. Um buraco é um pacote perdido ou ainda por chegar.
    pub seq: u32,
    /// Hora da captura no relógio de quem mandou, em microssegundos.
    pub time_us: u64,
    /// Volume que quem mandou mediu, em dB: de -127 a 0.
    pub level_db: f32,
    /// Depois deste vem uma pausa, não uma perda.
    pub last: bool,
    pub data: Bytes,
}

/// Um quadro de vídeo que chegou. Eles saem na ordem, e depois de um buraco só voltam num
/// quadro-chave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrame {
    pub who: Arc<str>,
    pub track: VideoTrack,
    pub layer: Layer,
    /// Muda quando a trilha é ligada de novo ou a conexão é outra: a sequência recomeça.
    pub epoch: u16,
    pub seq: u32,
    pub time_us: u64,
    pub key: bool,
    pub data: Bytes,
}

/// Por que a conexão com alguém não dá certo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Error)]
#[serde(rename_all = "camelCase")]
pub enum LinkFailure {
    #[error("não achei um caminho de rede até essa pessoa")]
    Unreachable,
    #[error("o app dessa pessoa ainda não viu você neste canal")]
    NotSeen,
    #[error("a conexão parou de responder")]
    Silent,
    #[error("chegaram dados estragados dessa pessoa")]
    BadData,
    #[error("o app dessa pessoa recusou o que chegou daqui")]
    Refused,
    #[error("a outra pessoa fechou a conexão")]
    ClosedThere,
    #[error("a sua identidade está aberta em outro PC, e essa pessoa já fala com ele")]
    OpenElsewhere,
    #[error("a conexão foi refeita a pedido")]
    Retried,
}

/// Como está a conexão com uma pessoa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkState {
    Connecting,
    /// De pé, de um PC pro outro.
    Direct,
    /// De pé, passando por um servidor de reserva do iroh.
    Relayed,
    /// Esteve de pé e caiu, ou parou de responder faz pouco.
    Reconnecting,
    /// Já tentou algumas vezes. Continua tentando.
    Failed(LinkFailure),
    /// O app dessa pessoa é de uma versão sem esta mídia.
    NeedsUpdate,
    /// O dela é mais novo e não aceita mais esta mídia: quem precisa atualizar é este PC.
    MineIsOld,
}

impl LinkState {
    /// Dá pra conversar agora.
    pub fn is_up(self) -> bool {
        matches!(self, Self::Direct | Self::Relayed)
    }
}

/// A conexão com uma pessoa, pra tela, pro diagnóstico e pra decidir quanto mandar.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkView {
    pub who: Arc<str>,
    pub state: LinkState,
    /// O caminho é direto e não sai da rede de casa. Falso em qualquer outro caso: só tem
    /// sentido com [`LinkState::Direct`]. Leva até 1 s pra acompanhar o caminho, e uma VPN que usa
    /// endereço de rede de casa também conta.
    pub same_network: bool,
    /// Segundos neste estado.
    pub secs: u32,
    /// A presença não vê mais a pessoa, mas a mídia de pé segura ela no canal.
    pub held: bool,
    /// Tentativas desde que caiu.
    pub attempts: u32,
    /// Quanto dá pra mandar pra essa pessoa, somando tudo.
    ///
    /// - **Vazio** até haver medida de verdade: com vídeo passando por uns 0,5 s. Só com voz
    ///   não há medida. Volta a ficar vazio numa conexão nova e quando o caminho troca entre
    ///   direto e intermediário. De um endereço direto pra outro, continua valendo.
    /// - **Nasce** em 2 vezes o que passou, e pelo menos em 1 Mbps, ou em 85% do que passou se já
    ///   fez fila.
    /// - **Cresce** enquanto o vídeo usa mais da metade da parte dele (ela menos 80 kbps), a fila
    ///   está abaixo de 20 ms e a perda é pouca: 4 vezes por segundo até descer pela primeira vez. Depois disso começa
    ///   em 5% por segundo e acelera até 50%. Então nunca passa muito de 2 vezes o que sai.
    /// - **Desce** direto pra 85% do que está chegando assim que passa de 40 ms de fila.
    /// - **Sem vídeo saindo** fica parada no último valor.
    ///
    /// Use até 80% dela: o resto é folga pra voz e pros quadros-chave.
    pub bandwidth_bps: Option<u64>,
    /// `bandwidth_bps` é só um piso: nada mostrou até onde o caminho vai. Acontece quando a imagem
    /// usa pouco, como numa tela parada, e aí a conta não sobe por falta de prova. Dá pra pedir
    /// mais, de olho em `queue_ms` e `loss_out`: o vídeo sai daqui num ritmo que cresce aos poucos,
    /// e volta a ser falso assim que aparece fila, perda ou atraso, por uns 10 s.
    pub bandwidth_is_floor: bool,
    /// Ida e volta até ela.
    pub rtt_ms: Option<u32>,
    /// Quanto o que eu mando está esperando em fila no caminho. É o que atrasa a voz.
    ///
    /// Não depende de vídeo: vale só com voz, ou em silêncio, a cada 250 ms. `None` até haver
    /// três medidas (uns 0,75 s numa conexão nova ou depois de trocar de caminho).
    ///
    /// É a diferença pro menor tempo já visto. Uma fila que não sai do lugar continua contando,
    /// e só perde 30 ms por minuto. Se a conexão já nasce com fila, ela só aparece quando
    /// esvaziar pela primeira vez.
    ///
    /// Acima de 40 ms o vídeo sai mais devagar, e com 100 ms ele para até esvaziar. O que ficar
    /// parado mais de 0,7 s é descartado.
    pub queue_ms: Option<u32>,
    /// Quanto a chegada da voz dela varia na rede, de um pacote pro outro. Não conta a espera na
    /// fila de som. `None` até 0,5 s de voz, e recomeça em cada conexão; no silêncio fica no
    /// último valor.
    pub jitter_ms: Option<u32>,
    /// Som dela que se perdeu até aqui, de 0 a 1.
    pub loss_in: Option<f32>,
    /// Som meu que se perdeu até ela, de 0 a 1.
    pub loss_out: Option<f32>,
    /// Ela quer ver a minha câmera e a minha tela.
    pub wants_camera: bool,
    pub wants_screen: bool,
}

/// Quais trilhas uma pessoa está mandando.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sending {
    pub voice: bool,
    pub camera: bool,
    pub screen: bool,
    pub screen_sound: bool,
}

/// Um jambo que acertou alguém.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hit {
    /// Id de quem levou.
    pub at: String,
    pub on: VideoTrack,
    /// Ponto do quadro, de 0 a 1.
    pub x: f32,
    pub y: f32,
}

/// Por que a mídia com alguém caiu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Down {
    /// A pessoa saiu do canal (ou eu saí). Não tenta de novo.
    Left,
    /// Falhou. Tenta de novo sozinho.
    Failed(LinkFailure),
}

#[derive(Debug, Clone, PartialEq)]
pub enum MediaEvent {
    /// A mídia com essa pessoa está de pé.
    Up {
        who: Arc<str>,
    },
    /// Caiu.
    Down {
        who: Arc<str>,
        why: Down,
    },
    /// O estado da conexão mudou. Os números de depois vêm de [`Media::links`].
    Link(LinkView),
    /// A identidade dessa pessoa está aberta em dois PCs. A conversa segue com o último que
    /// entrou, e o outro é recusado com [`LinkFailure::OpenElsewhere`].
    OpenTwice {
        who: Arc<str>,
    },
    /// O que a pessoa está mandando.
    Sending {
        who: Arc<str>,
        sending: Sending,
    },
    /// O que a pessoa quer ver de mim.
    Wants {
        who: Arc<str>,
        camera: bool,
        screen: bool,
    },
    /// Tecla de falar apertada e telas que a pessoa está vendo. Quando a mídia cai, vale o
    /// contrário de tudo até ela voltar e contar de novo.
    Activity {
        who: Arc<str>,
        talking: bool,
        viewing: Vec<String>,
    },
    Jambo {
        who: Arc<str>,
        hit: Hit,
    },
    /// Alguém precisa de um quadro-chave desta versão. No máximo 1 por segundo.
    NeedKeyframe {
        track: VideoTrack,
        layer: Layer,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MediaError {
    #[error("essa pessoa não está no canal")]
    NotHere,
    #[error("essa trilha está desligada")]
    TrackOff,
    #[error("passou do limite de {max} bytes")]
    TooBig { max: usize },
    #[error("valor fora do limite")]
    OutOfLimits,
}

/// A mídia deste PC. Barato de clonar. Mandar e perguntar não espera nada: pode ser chamado
/// de qualquer thread.
#[derive(Debug, Clone)]
pub struct Media {
    shared: Arc<Shared>,
}

impl Media {
    /// Liga a mídia. Antes disso este PC recusa conexões e não conta que é da versão nova.
    /// Devolve por onde saem os avisos. Chamar de novo troca quem recebe.
    pub fn enable(&self) -> mpsc::UnboundedReceiver<MediaEvent> {
        self.shared.enable()
    }

    /// Liga uma trilha minha: quem está no canal fica sabendo. Ligar de novo recomeça ela.
    pub fn start(&self, track: Track) {
        self.shared.set_track(track, true);
    }

    pub fn stop(&self, track: Track) {
        self.shared.set_track(track, false);
    }

    /// Manda um pacote de som pra todos do canal.
    pub fn send_sound(&self, track: SoundTrack, packet: OutSound) -> Result<(), MediaError> {
        self.shared.send_sound(track, packet)
    }

    /// Manda um quadro pra quem está vendo e recebe esta versão. Devolve pra quantos foi.
    pub fn send_video(
        &self,
        track: VideoTrack,
        layer: Layer,
        frame: OutFrame,
    ) -> Result<usize, MediaError> {
        self.shared.send_video(track, layer, frame)
    }

    /// Escolhe a versão que uma pessoa recebe. `None` para o vídeo só pra ela, com o som da
    /// tela junto. Começa na boa, e a escolha vale também se ela sair do canal e voltar.
    /// Trocar de versão pede um quadro-chave da nova e segue na antiga até ele chegar.
    pub fn serve(
        &self,
        who: &str,
        track: VideoTrack,
        layer: Option<Layer>,
    ) -> Result<(), MediaError> {
        self.shared.serve(who, track, layer)
    }

    /// O som da tela vai (ou não) pra essa pessoa. Com mais de 70 ms de fila até ela, ele também
    /// para e só a voz sai. Numa internet fraca, volta depois de 3 s sem fila.
    ///
    /// Começa indo, mas só junto com a tela: ligada, querida por ela e com versão escolhida em
    /// [`serve`](Self::serve).
    pub fn serve_sound(&self, who: &str, on: bool) -> Result<(), MediaError> {
        self.shared.serve_sound(who, on)
    }

    /// Quero (ou não) ver a câmera ou a tela de alguém. Começa sem querer, e vale até a pessoa
    /// sair do canal, mesmo que a conexão caia e volte. O som da tela acompanha a tela.
    pub fn watch(&self, who: &str, track: VideoTrack, on: bool) -> Result<(), MediaError> {
        self.shared.watch(who, track, on)
    }

    /// A imagem de alguém estragou aqui: para e pede um quadro-chave.
    pub fn ask_keyframe(&self, who: &str, track: VideoTrack) -> Result<(), MediaError> {
        self.shared.ask_keyframe(who, track)
    }

    /// Veio dessa pessoa um quadro que não abre. Uns poucos passam; quem insiste perde a
    /// conexão com [`LinkFailure::BadData`]. Não pede quadro-chave: isso é o `ask_keyframe`.
    pub fn report_bad(&self, who: &str) -> Result<(), MediaError> {
        self.shared.report_bad(who)
    }

    /// Conta pra todos se a tecla de falar está apertada e que telas estou vendo.
    pub fn set_activity(&self, talking: bool, viewing: &[String]) -> Result<(), MediaError> {
        self.shared.set_activity(talking, viewing)
    }

    /// Mostra pra todos um jambo que eu acertei.
    pub fn toss_jambo(&self, hit: &Hit) -> Result<(), MediaError> {
        self.shared.toss_jambo(hit)
    }

    /// Todos do canal, com o estado da conexão.
    pub fn links(&self) -> Vec<LinkView> {
        self.shared.views()
    }

    /// Tenta de novo com alguém agora, sem esperar. Se a conexão está de pé, fecha e liga de
    /// novo: sai um `Down` com [`LinkFailure::Retried`] e depois um `Up`.
    pub fn retry(&self, who: &str) -> Result<(), MediaError> {
        self.shared.retry(who)
    }

    /// Essa pessoa está numa versão anterior a esta mídia? Vale também pra quem está fora do
    /// meu canal. `None` enquanto não dá pra saber.
    pub fn needs_update(&self, who: &str) -> Option<bool> {
        self.shared.needs_update(who)
    }

    /// Por onde sai o som que chega. Um leitor só.
    pub fn sound(&self) -> SoundReceiver {
        SoundReceiver(self.shared.clone())
    }

    /// Por onde sai o vídeo que chega. Um leitor só.
    pub fn video(&self) -> VideoReceiver {
        VideoReceiver(self.shared.clone())
    }

    pub(crate) fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }
}

/// O nó fechou: não vem mais nada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a mídia foi fechada")]
pub struct Closed;

macro_rules! receiver {
    ($(#[$doc:meta])* $name:ident, $field:ident, $item:ty) => {
        $(#[$doc])*
        #[derive(Debug)]
        pub struct $name(Arc<Shared>);

        impl $name {
            /// O próximo, se já chegou.
            pub fn try_next(&self) -> Result<Option<$item>, Closed> {
                self.0.$field.try_pop().map_err(|()| Closed)
            }

            /// Espera o próximo numa thread comum, até `limit`.
            pub fn next_within(&self, limit: Duration) -> Result<Option<$item>, Closed> {
                self.0.$field.pop_wait(limit).map_err(|()| Closed)
            }

            /// Espera o próximo numa tarefa. `None` quando o nó fecha.
            pub async fn next(&mut self) -> Option<$item> {
                self.0.$field.pop().await
            }
        }
    };
}

receiver!(
    /// O som que chega. Quem não busca perde o mais velho.
    SoundReceiver,
    sound,
    SoundPacket
);
receiver!(
    /// O vídeo que chega. Quem não busca a tempo volta a receber num quadro-chave.
    VideoReceiver,
    video,
    VideoFrame
);

/// Quanto som pode esperar dentro do iroh. O padrão dele é 1 MiB, que seriam minutos de voz
/// velha. A fila de verdade é a nossa, que sabe a idade de cada pacote.
const DATAGRAM_BUFFER: usize = 2 * 1024;

/// Datagramas que chegaram e ninguém leu ainda, em bytes.
const DATAGRAMS_WAITING: usize = 64 * 1024;
/// Quanto de um stream só pode estar a caminho sem ser lido.
const STREAM_WINDOW: u32 = 1024 * 1024;
/// O mesmo, somando todos os streams de quem ainda não foi confirmado. Vale também pro
/// gossip, que lê tudo na hora.
const DOOR_WINDOW: u32 = 128 * 1024;
/// Streams de ida e volta: só a trilha de controle usa.
const MAX_TALKS: u32 = 2;

/// Caminho mudo por isso é largado, e o iroh passa pro outro que estiver aberto. O padrão dele
/// são 15 s.
const PATH_IDLE: Duration = Duration::from_millis(1_500);
const PATH_ALIVE: Duration = Duration::from_millis(400);

/// Quanto uma porta nova espera saber o próprio endereço público.
const SIDE_ADDRESS_WAIT: Duration = Duration::from_secs(5);

/// Espera este PC saber o próprio endereço público, até `limit`. Quem liga pra alguém antes disso não
/// diz por onde ser achado, e acaba batendo primeiro no roteador do outro (ADR 0027).
pub(crate) async fn know_my_address(endpoint: &iroh::Endpoint, limit: Duration) {
    let start = std::time::Instant::now();
    let known = || {
        link::public_addresses(endpoint)
            .iter()
            .any(|ip| ip.is_ipv4())
    };
    while !known() && start.elapsed() < limit {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tracing::info!(
        sei = known(),
        ms = start.elapsed().as_millis() as u64,
        "o endereço público deste PC"
    );
}

/// Como abrir uma porta nova só pra uma pessoa (ADR 0029). Ela não se anuncia em lugar nenhum.
pub(crate) fn side_opener() -> Opener {
    Opener::new(|relay| async move {
        let side = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(iroh::RelayMode::custom([relay]))
            .transport_config(transport_config())
            .bind()
            .await
            .map_err(|err| tracing::warn!("a porta nova não abriu: {err:#}"))
            .ok()?;
        know_my_address(&side, SIDE_ADDRESS_WAIT).await;
        Some(side)
    })
}

/// O que muda no transporte. Vale pro endpoint inteiro, porque quem aceita uma conexão não
/// escolhe por protocolo. O gossip não usa datagramas.
pub(crate) fn transport_config() -> QuicTransportConfig {
    QuicTransportConfig::builder()
        .datagram_send_buffer_size(DATAGRAM_BUFFER)
        .datagram_receive_buffer_size(Some(DATAGRAMS_WAITING))
        .stream_receive_window(STREAM_WINDOW.into())
        .receive_window(DOOR_WINDOW.into())
        .max_concurrent_uni_streams(MAX_STREAMS.into())
        .max_concurrent_bidi_streams(MAX_TALKS.into())
        .default_path_max_idle_timeout(PATH_IDLE)
        .default_path_keep_alive_interval(PATH_ALIVE)
        .build()
}
