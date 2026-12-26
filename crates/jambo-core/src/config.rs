//! Configuração do grupo.
//!
//! Na v1 existe um grupo só. O código do grupo é o segredo que faz os PCs se
//! acharem na DHT: quem não tem o código não encontra o grupo.
//!
//! O código **não** fica no app nem no repositório: cada pessoa digita na
//! tela de entrada o código que recebeu da galera, e ele fica salvo só no PC
//! dela (ADR 0010). Assim o instalador pode ser público sem abrir o grupo.

use crate::{
    error::{CoreError, Result},
    photo,
};

/// Tamanho mínimo do código do grupo. Curto demais dá pra adivinhar.
pub const MIN_GROUP_CODE_CHARS: usize = 12;

/// Tamanho máximo do código do grupo.
pub const MAX_GROUP_CODE_CHARS: usize = 128;

/// Quanto um carimbo de mudança pode estar à frente do nosso relógio. Mais
/// que isso é relógio errado (ou malícia) e a mudança é ignorada.
pub const MAX_CLOCK_SKEW_MS: u64 = 5 * 60 * 1000;

/// Intervalo entre dois anúncios de presença.
pub const HEARTBEAT_SECS: u64 = 5;

/// Depois desse tempo sem anúncio, o membro aparece como offline.
pub const OFFLINE_AFTER_SECS: u64 = 15;

/// A cada quantos anúncios de presença o perfil (nome e foto) vai junto.
pub const PROFILE_EVERY_N_HEARTBEATS: u64 = 6;

/// Tamanho máximo da foto de perfil, já em data URL.
pub const MAX_AVATAR_BYTES: usize = 48 * 1024;

/// Maior lado da foto de perfil, em pontos. O app manda 128.
pub const MAX_AVATAR_SIDE: u32 = 1024;

/// Tamanho máximo do banner do perfil, já em data URL. Pequeno de propósito: ele passa pela
/// mesma internet que a voz.
pub const MAX_BANNER_BYTES: usize = 32 * 1024;

/// Depois de quantos segundos sem conexão o nó refaz a entrada no grupo.
pub const RETRY_MIN_SECS: u64 = 5;

/// Espera máxima entre duas tentativas de refazer a conexão.
pub const RETRY_MAX_SECS: u64 = 60;

/// Tamanho máximo de uma mensagem no gossip. Precisa caber a foto.
pub const MAX_GOSSIP_MESSAGE_BYTES: usize = 64 * 1024;

/// Tamanho máximo de uma mensagem do WebRTC. Com a assinatura ainda cabe em
/// [`MAX_GOSSIP_MESSAGE_BYTES`].
pub const MAX_SIGNAL_BYTES: usize = 60 * 1024;

/// Máximo de pessoas lembradas, contando quem está offline. Cada uma pode ter
/// uma foto de [`MAX_AVATAR_BYTES`].
pub const MAX_MEMBERS: usize = 64;

/// Quanto esperar a despedida sair pela rede ao fechar o app.
pub const GOODBYE_MS: u64 = 300;

/// Quanto esperar a rede fechar depois da despedida.
pub const CLOSE_MS: u64 = 1_000;

/// Servidores STUN públicos que o WebRTC usa pra descobrir o endereço
/// público de cada PC.
pub const STUN_SERVERS: &[&str] = &[
    "stun:stun.l.google.com:19302",
    "stun:stun.cloudflare.com:3478",
];

/// Confere o código digitado e tira espaços das pontas.
pub fn clean_group_code(code: &str) -> Result<String> {
    let code = code.trim();
    let chars = code.chars().count();
    if chars < MIN_GROUP_CODE_CHARS {
        return Err(CoreError::GroupCodeTooShort {
            min: MIN_GROUP_CODE_CHARS,
        });
    }
    if chars > MAX_GROUP_CODE_CHARS {
        return Err(CoreError::GroupCodeTooLong {
            max: MAX_GROUP_CODE_CHARS,
        });
    }
    Ok(code.to_owned())
}

/// Confere se a foto é mesmo uma imagem em data URL (JPEG, PNG ou WebP, em
/// base64) e se cabe em [`MAX_AVATAR_SIDE`]. Qualquer outra coisa é recusada, venha da tela
/// ou da rede, sem abrir a imagem.
pub fn is_valid_avatar(avatar: &str) -> bool {
    const PREFIXES: [&str; 3] = [
        "data:image/jpeg;base64,",
        "data:image/png;base64,",
        "data:image/webp;base64,",
    ];
    let Some(data) = PREFIXES.iter().find_map(|p| avatar.strip_prefix(p)) else {
        return false;
    };
    if avatar.len() > MAX_AVATAR_BYTES {
        return false;
    }
    let size = photo::from_base64(data).and_then(|image| photo::size(&image));
    size.is_some_and(|(width, height)| width.max(height) <= MAX_AVATAR_SIDE)
}

/// O mesmo do [`is_valid_avatar`], pro banner do perfil.
pub fn is_valid_banner(banner: &str) -> bool {
    banner.len() <= MAX_BANNER_BYTES && is_valid_avatar(banner)
}

/// Nome inicial do grupo. Depois a galera pode renomear pelo app.
pub fn group_name() -> &'static str {
    match option_env!("JAMBO_GROUP_NAME") {
        Some(name) if !name.trim().is_empty() => name,
        _ => "Nosso grupo",
    }
}

/// Nome do tópico no gossip, derivado do código do grupo.
pub fn topic_name(code: &str) -> String {
    format!("jambo-talk/v1/{code}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codigo_curto_e_recusado_e_espacos_saem() {
        assert!(clean_group_code("curto").is_err());
        assert!(clean_group_code(&"x".repeat(200)).is_err());
        assert_eq!(
            clean_group_code("  jambo-ABCD-EFGH-JKLM  ").unwrap(),
            "jambo-ABCD-EFGH-JKLM"
        );
    }

    #[test]
    fn so_imagem_vale_como_foto() {
        use photo::fake;
        let url = |kind: &str, image: Vec<u8>| {
            is_valid_avatar(&format!(
                "data:image/{kind};base64,{}",
                fake::base64(&image)
            ))
        };
        assert!(url("jpeg", fake::jpeg(128, 128)));
        assert!(url("png", fake::png(1024, 1024)));
        assert!(!url("png", fake::png(1025, 8)));
        assert!(!url("jpeg", fake::jpeg(8, 30_000)));
        // Só o começo, sem o tamanho.
        assert!(!is_valid_avatar("data:image/jpeg;base64,/9j/4AAQSkZJRg=="));
        assert!(!is_valid_avatar("data:text/html;base64,PHNjcmlwdD4="));
        assert!(!is_valid_avatar("javascript:alert(1)"));
        assert!(!is_valid_avatar("data:image/jpeg;base64,<script>"));
        assert!(!is_valid_avatar("data:image/jpeg;base64,"));
    }
}
