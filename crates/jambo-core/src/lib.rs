//! Núcleo do Jambo Talk.
//!
//! Tudo o que não depende de tela mora aqui, pra poder ser testado com `cargo test`:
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
//! - [`views`]: o que o núcleo conta pro resto do app.
//! - [`error`]: os erros, já com o texto que a tela mostra.
//! - `lab`: nós de teste dentro do próprio PC. Só com a feature `lab`.
//! - [`media`]: voz, câmera e tela direto entre os PCs do mesmo canal.
//! - [`node`]: liga tudo à rede: endpoint do iroh, gossip e descoberta pela DHT.
//!
//! Quem chama o [`Node`] e ouve os [`CoreEvent`] é o programa final, o `jambo-talk`.

pub mod blob;
pub mod channels;
pub mod clock;
pub mod config;
mod door;
pub mod error;
mod files;
mod flood;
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
    ChannelView, CheckState, GroupInfo, GroupView, MemberView, Nat, NetReport, NetStatus,
    OtherGroup, OwnAddress, Problem, ProfileView, SignalFrom, Surroundings,
};
