//! Núcleo do Jambo Talk.
//!
//! Tudo o que não depende de tela mora aqui, sem nenhuma dependência do Tauri,
//! pra poder ser testado com `cargo test`:
//!
//! - [`config`]: código e nome do grupo, tempos e servidores STUN.
//! - [`clock`]: confere a hora do PC, que a busca do grupo precisa certa.
//! - [`channels`]: nome do grupo e canais, criados pela galera.
//! - [`identity`]: a chave do iroh, que é a identidade de cada PC.
//! - [`names`]: limite e limpeza dos nomes, digitados aqui ou vindos da rede.
//! - [`store`]: perfil e membros já vistos, salvos em JSON no disco.
//! - [`wire`]: o formato das mensagens trocadas entre os PCs, assinadas.
//! - [`presence`]: quem está online, em qual canal, com mic e câmera.
//! - `files`: ler e gravar sem perder o que já existia.
//! - `neighbors`: quem está conectado direto e o que fazer com cada evento.
//! - `photo`: o tamanho de uma foto, lido sem abrir a imagem.
//! - [`privacy`]: esconde IPs e segredos de um log antes de ele sair do PC.
//! - [`views`]: os tipos que atravessam a ponte pro front.
//! - [`error`]: os erros, já com o texto que a tela mostra.
//! - `lab`: nós de teste dentro do próprio PC. Só com a feature `lab`.
//! - [`media`]: voz, câmera e tela direto entre os PCs do mesmo canal.
//! - [`node`]: liga tudo à rede: endpoint do iroh, gossip e descoberta pela DHT.
//!
//! O app Tauri (`src-tauri`) só traduz os comandos do front em chamadas ao
//! [`Node`] e repassa os [`CoreEvent`] pro front.

pub mod blob;
pub mod channels;
pub mod clock;
pub mod config;
mod door;
pub mod error;
mod files;
pub mod identity;
#[cfg(any(test, feature = "lab"))]
pub mod lab;
pub mod media;
pub mod motion;
pub mod names;
mod neighbors;
pub mod node;
pub mod parts;
mod photo;
pub mod presence;
pub mod privacy;
pub mod sounds;
pub mod store;
pub mod views;
pub mod wire;

pub use blob::Blob;
pub use error::CoreError;
pub use node::{CoreEvent, Node, NodeConfig};
pub use views::{
    ChannelView, CheckState, GroupInfo, GroupView, MemberView, NetReport, NetStatus, OtherGroup,
    Problem, ProfileView, SignalFrom,
};
