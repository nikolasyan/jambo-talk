//! As regras da chamada e da interface, sem desenho, sem rede e sem aparelhos.
//!
//! Tudo passa por `App`: a pessoa age (`act`), algo acontece (`on`) ou o tempo passa
//! (`tick`), e a resposta é a lista do que fazer, na ordem. Quem junta as partes executa cada
//! `Effect` e devolve o resultado como `Event`. A interface lê o estado e manda `Action`.
#![forbid(unsafe_code)]

mod app;
mod audience;
mod budget;
mod call;
pub mod crash;
mod cx;
mod here;
mod io;
mod legacy;
pub mod links;
mod mic;
pub mod net;
pub mod problems;
pub mod settings;
pub mod storage;
pub mod texts;
pub mod tiles;
pub mod updates;

pub use app::{
    App, Export, FailedAt, Failure, Field, Form, MicTest, Panel, Phase, Screen, SoundTest,
};
pub use budget::{CutReason, Plan};
pub use call::{Call, Capture, Link, Picker, Talk};
pub use io::*;
pub use mic::{Mic, MicButton};

#[cfg(test)]
mod tests;
