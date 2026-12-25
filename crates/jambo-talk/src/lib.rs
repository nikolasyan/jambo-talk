//! O programa final do Jambo Talk: liga as regras (`jambo-app`) às telas (`jambo-ui`), à rede
//! (`jambo-core`), ao som (`jambo-media`), à imagem (`jambo-video`) e ao Windows (`jambo-pc`).
//! Não decide nada: executa cada `Effect` e devolve o que aconteceu como `Event`.
#![cfg(windows)]

pub mod alone;
pub mod capture;
pub mod comeback;
pub mod incoming;
pub mod jobs;
pub mod mail;
pub mod metrics;
pub mod net;
pub mod outside;
pub mod picture;
pub mod program;
pub mod session;
pub mod sound;
pub mod tones;
pub mod window;

#[cfg(test)]
mod tests;
