//! Erros do núcleo.

use thiserror::Error;

/// Tudo o que pode dar errado no núcleo, já com uma mensagem que dá pra
/// mostrar pro usuário.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("não consegui ler ou gravar os arquivos do app: {0}")]
    Io(#[from] std::io::Error),

    #[error("arquivo salvo com formato inválido: {0}")]
    Json(#[from] serde_json::Error),

    #[error("mensagem da rede com formato inválido")]
    Decode,

    #[error("mensagem da rede com assinatura inválida")]
    BadSignature,

    #[error("não consegui abrir a conexão de rede: {0}")]
    Network(String),

    #[error("canal desconhecido: {0}")]
    UnknownChannel(String),

    #[error("o nome não pode ficar vazio")]
    EmptyName,

    #[error("a foto passou do limite de {max} KB")]
    AvatarTooBig { max: usize },

    #[error("identificador de membro inválido")]
    BadMemberId,
}

pub type Result<T, E = CoreError> = std::result::Result<T, E>;
