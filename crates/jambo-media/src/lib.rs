//! Som e vídeo do Jambo Talk sem o navegador.
//!
//! Este crate fala direto com o Windows e não conhece o Tauri nem as telas: segue
//! igual quando elas também saírem do navegador. Por enquanto tem só o som da tela
//! compartilhada ([`loopback`]).

pub mod loopback;
pub mod pcm;
