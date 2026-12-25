//! Erros do núcleo.

use thiserror::Error;

/// Tudo o que pode dar errado no núcleo, já com uma mensagem que dá pra
/// mostrar pro usuário.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("não consegui ler ou gravar os arquivos do app: {0}")]
    Io(#[from] std::io::Error),

    #[error("não consegui ler {file}: {source}")]
    Unreadable {
        file: String,
        source: std::io::Error,
    },

    #[error("arquivo salvo com formato inválido: {0}")]
    Json(#[from] serde_json::Error),

    #[error("mensagem da rede com formato inválido")]
    Decode,

    #[error("mensagem da rede com assinatura inválida")]
    BadSignature,

    #[error("mensagem da rede fora dos limites: {0}")]
    OutOfLimits(&'static str),

    #[error("não consegui abrir a conexão de rede: {0}")]
    Network(String),

    #[error("canal desconhecido: {0}")]
    UnknownChannel(String),

    #[error("o nome não pode ficar vazio")]
    EmptyName,

    #[error("a foto passou do limite de {max} KB")]
    AvatarTooBig { max: usize },

    #[error("o banner passou do limite de {max} KB")]
    BannerTooBig { max: usize },

    #[error("o banner precisa ser uma imagem JPEG, PNG ou WebP de até 1024 × 1024")]
    InvalidBanner,

    #[error("a foto que se mexe passou dos limites ou veio estragada")]
    InvalidMotion,

    #[error("o som passou de {max} segundos ou veio estragado")]
    InvalidSound { max: u32 },

    #[error("identificador de membro inválido")]
    BadMemberId,

    #[error("o nome passou de {max} letras")]
    NameTooLong { max: usize },

    #[error("o grupo já tem o máximo de {max} canais")]
    TooManyChannels { max: usize },

    #[error("o canal Geral não pode ser apagado")]
    CannotDeleteGeneral,

    #[error("o código do grupo precisa ter pelo menos {min} letras")]
    GroupCodeTooShort { min: usize },

    #[error("o código do grupo passou de {max} letras")]
    GroupCodeTooLong { max: usize },

    #[error("a foto precisa ser uma imagem JPEG, PNG ou WebP de até 1024 × 1024")]
    InvalidAvatar,
}

pub type Result<T, E = CoreError> = std::result::Result<T, E>;
