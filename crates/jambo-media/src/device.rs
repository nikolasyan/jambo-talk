//! Os aparelhos de som, atrás de traits. Os do Windows ficam em `wasapi.rs`; os de
//! mentira, em [`crate::fake`].

use crate::loopback::Source;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Microfone.
    Input,
    /// Fone ou caixa de som.
    Output,
}

/// O nome interno do Windows pro aparelho. É o mesmo depois de reiniciar o PC, mas pode
/// mudar se um USB for ligado em outra porta. Não é o id que o navegador dava.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeviceId(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: DeviceId,
    /// Como o Windows mostra.
    pub name: String,
}

/// Que aparelho usar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Choice {
    /// O padrão do Windows, seguindo ele quando muda.
    #[default]
    Default,
    /// Este. Se não estiver conectado, vale o padrão até ele voltar.
    Only(DeviceId),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeviceError {
    #[error("o Windows não tem nenhum aparelho desse tipo")]
    NoDevice,
    #[error("o aparelho foi desconectado ou desligado")]
    Gone,
    #[error("outro programa está usando o aparelho sozinho")]
    Busy,
    #[error("a privacidade do Windows não deixa o app usar o microfone")]
    Blocked,
    #[error("o serviço de som do Windows está parado")]
    ServiceStopped,
    #[error("o aparelho não respondeu")]
    NoAnswer,
    #[error("o Windows recusou o aparelho: {0}")]
    Other(String),
}

/// Um aparelho aberto. Soltar fecha.
pub trait Stream: Send {
    /// Por que ele parou sozinho, se parou.
    fn failure(&self) -> Option<DeviceError>;
}

/// Recebe som mono a 48 kHz e a hora da primeira amostra, em microssegundos (QPC). Roda na
/// thread do aparelho: não pode alocar, travar nem escrever no log.
pub type Feed = Box<dyn FnMut(&[f32], u64) + Send>;

/// Enche com som estéreo a 48 kHz. Também roda na thread do aparelho.
pub type Fill = Box<dyn FnMut(&mut [f32]) + Send>;

/// Recebe o som da tela em pedaços de 20 ms (ver [`crate::loopback::Capture::start_timed`]).
pub type ScreenFeed = Box<dyn FnMut(&[i16], u64) -> bool + Send>;

pub trait Devices: Send + Sync {
    /// Os que estão conectados agora.
    fn list(&self, direction: Direction) -> Result<Vec<Device>, DeviceError>;
    fn default_id(&self, direction: Direction) -> Result<Option<DeviceId>, DeviceError>;
    /// Vai no ouvido, segundo o Windows: não há eco pra tirar. Um fone ligado no plugue
    /// comum pode aparecer como caixa de som.
    fn is_headphones(&self, _id: &DeviceId) -> bool {
        false
    }
    /// Os `open_*` só voltam quando o aparelho abriu, ou depois de alguns segundos.
    fn open_input(&self, id: &DeviceId, feed: Feed) -> Result<Box<dyn Stream>, DeviceError>;
    fn open_output(&self, id: &DeviceId, fill: Fill) -> Result<Box<dyn Stream>, DeviceError>;
    /// Escuta tudo que sai numa caixa de som, de todos os programas.
    fn open_loopback(&self, id: &DeviceId, feed: Feed) -> Result<Box<dyn Stream>, DeviceError>;
    /// O som de um programa, ou o de todos menos um.
    fn open_screen(&self, source: Source, feed: ScreenFeed) -> Result<Box<dyn Stream>, String>;
}
