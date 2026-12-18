//! Configuração do grupo.
//!
//! Na v1 existe um grupo só. O código do grupo é o segredo que faz os PCs se
//! acharem na DHT: quem não tem o código não encontra o grupo.
//!
//! O código **não** fica no repositório. Ele entra na hora do build pela
//! variável de ambiente `JAMBO_GROUP_CODE` (no GitHub Actions, vem de um
//! secret). Sem ela, o app usa um código de desenvolvimento, que só serve pra
//! testar em casa.

/// Código usado quando o app é compilado sem `JAMBO_GROUP_CODE`.
pub const DEV_GROUP_CODE: &str = "jambo-talk-desenvolvimento";

/// Canais de voz fixos da v1, na ordem em que aparecem.
pub const CHANNELS: &[&str] = &["Geral", "Jogatina", "Só de boa", "Estudos"];

/// Intervalo entre dois anúncios de presença.
pub const HEARTBEAT_SECS: u64 = 5;

/// Depois desse tempo sem anúncio, o membro aparece como offline.
pub const OFFLINE_AFTER_SECS: u64 = 15;

/// A cada quantos anúncios de presença o perfil (nome e foto) vai junto.
pub const PROFILE_EVERY_N_HEARTBEATS: u64 = 6;

/// Tamanho máximo da foto de perfil, já em data URL.
pub const MAX_AVATAR_BYTES: usize = 48 * 1024;

/// Tamanho máximo de uma mensagem no gossip. Precisa caber a foto.
pub const MAX_GOSSIP_MESSAGE_BYTES: usize = 64 * 1024;

/// Servidores STUN públicos que o WebRTC usa pra descobrir o endereço
/// público de cada PC.
pub const STUN_SERVERS: &[&str] = &[
    "stun:stun.l.google.com:19302",
    "stun:stun.cloudflare.com:3478",
];

/// Código do grupo embutido no build.
pub fn group_code() -> &'static str {
    match option_env!("JAMBO_GROUP_CODE") {
        Some(code) if !code.trim().is_empty() => code,
        _ => DEV_GROUP_CODE,
    }
}

/// Nome do grupo mostrado no topo da barra de canais.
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

/// Confere se o canal existe.
pub fn is_channel(name: &str) -> bool {
    CHANNELS.contains(&name)
}
