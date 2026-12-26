//! O som do Jambo Talk, direto com o Windows e sem navegador.
//!
//! Este crate não conhece a rede nem as telas. [`call::Sound`] junta tudo: microfone,
//! voz de quem está na chamada, saída e som da tela compartilhada.

mod alone;
pub mod apart;
mod boost;
pub mod call;
pub mod clean;
pub mod clip;
pub mod clock;
pub mod codec;
pub mod device;
pub mod fake;
mod keeper;
pub mod level;
pub mod loopback;
pub mod mic;
pub mod mixer;
#[cfg(test)]
mod no_alloc;
pub mod opus;
pub mod pcm;
pub mod process;
mod queue;
pub mod ring;
pub mod screen;
#[cfg(windows)]
pub mod wasapi;
pub mod watch;
#[cfg(windows)]
mod win;
