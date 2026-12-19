//! Confere se o relógio deste PC está certo.
//!
//! Os PCs se acham na DHT por um endereço que muda a cada minuto, calculado
//! com a hora do Windows. Com o relógio errado, o app procura no endereço
//! errado e não acha ninguém, mesmo com o código do grupo certo. Os
//! certificados da conexão também têm validade e podem falhar.
//!
//! A hora certa vem de servidores públicos, pelo protocolo SNTP: uma pergunta
//! e uma resposta de 48 bytes em UDP. Nada do grupo ou da pessoa vai junto.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::net::UdpSocket;

use crate::views::CheckState;

/// Servidores de hora públicos, na ordem em que são tentados.
const TIME_SERVERS: &[&str] = &[
    "time.cloudflare.com:123",
    "time.google.com:123",
    "pool.ntp.org:123",
];

/// Quanto esperar cada servidor.
const TIMEOUT: Duration = Duration::from_secs(4);

/// Diferença a partir da qual o relógio conta como errado. O app procura no
/// minuto atual e no anterior, então até 1 minuto ainda dá certo.
pub const MAX_CLOCK_OFFSET_SECS: i64 = 60;

/// Segundos entre 1900 (época do NTP) e 1970 (época do Unix).
const NTP_TO_UNIX_SECS: u64 = 2_208_988_800;

const PACKET: usize = 48;

/// Diferença entre o relógio do PC e a hora certa, em segundos. Positivo
/// quer dizer PC adiantado. `None` se nenhum servidor respondeu.
pub async fn offset_secs() -> Option<i64> {
    for server in TIME_SERVERS {
        match tokio::time::timeout(TIMEOUT, ask(server)).await {
            Ok(Ok(Some(ms))) => return Some((ms as f64 / 1000.0).round() as i64),
            Ok(Ok(None)) => tracing::debug!("{server} deu uma resposta inválida"),
            Ok(Err(err)) => tracing::debug!("{server} não respondeu a hora: {err}"),
            Err(_) => tracing::debug!("{server} demorou demais pra responder a hora"),
        }
    }
    None
}

/// O relógio com essa diferença está certo?
pub fn state(offset_secs: i64) -> CheckState {
    if offset_secs.abs() > MAX_CLOCK_OFFSET_SECS {
        CheckState::Failed
    } else {
        CheckState::Ok
    }
}

async fn ask(server: &str) -> std::io::Result<Option<i64>> {
    let address = tokio::net::lookup_host(server)
        .await?
        .next()
        .ok_or_else(|| std::io::Error::other("endereço não encontrado"))?;
    let local = if address.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let socket = UdpSocket::bind(local).await?;
    socket.connect(address).await?;

    let sent_at = unix_ms(SystemTime::now());
    let started = Instant::now();
    let request = request(sent_at);
    socket.send(&request).await?;
    let mut reply = [0u8; PACKET];
    let size = socket.recv(&mut reply).await?;
    // O fim sai do relógio que só anda pra frente: assim um acerto da hora
    // no meio da pergunta não estraga a conta.
    let received_at = sent_at + started.elapsed().as_millis() as i64;
    Ok(offset_ms(&request, &reply[..size], sent_at, received_at))
}

/// Pergunta de cliente (versão 4, modo 3), com a nossa hora no fim.
fn request(now_ms: i64) -> [u8; PACKET] {
    let mut packet = [0u8; PACKET];
    packet[0] = 0b00_100_011;
    packet[40..48].copy_from_slice(&to_ntp(now_ms));
    packet
}

/// Faz a conta do SNTP. `None` se a resposta não for da nossa pergunta.
fn offset_ms(request: &[u8], reply: &[u8], sent_at: i64, received_at: i64) -> Option<i64> {
    if reply.len() < PACKET {
        return None;
    }
    let mode = reply[0] & 0b111;
    let stratum = reply[1];
    // O servidor repete a hora que a gente mandou: se não bater, é resposta
    // de outra pergunta.
    if mode != 4 || !(1..=15).contains(&stratum) || reply[24..32] != request[40..48] {
        return None;
    }
    let server_in = from_ntp(&reply[32..40])?;
    let server_out = from_ntp(&reply[40..48])?;
    let ahead = ((sent_at - server_in) + (received_at - server_out)) / 2;
    Some(ahead)
}

fn to_ntp(unix_ms: i64) -> [u8; 8] {
    let ms = unix_ms.max(0) as u64;
    let secs = (ms / 1000 + NTP_TO_UNIX_SECS) as u32;
    let fraction = (((ms % 1000) << 32) / 1000) as u32;
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&secs.to_be_bytes());
    out[4..].copy_from_slice(&fraction.to_be_bytes());
    out
}

fn from_ntp(bytes: &[u8]) -> Option<i64> {
    let secs = u32::from_be_bytes(bytes[..4].try_into().ok()?) as u64;
    let fraction = u32::from_be_bytes(bytes[4..8].try_into().ok()?) as u64;
    if secs == 0 {
        return None;
    }
    // Em 2036 a contagem de 32 bits dá a volta e recomeça do zero.
    let secs = if secs < NTP_TO_UNIX_SECS {
        secs + (1 << 32)
    } else {
        secs
    };
    Some(((secs - NTP_TO_UNIX_SECS) * 1000 + ((fraction * 1000) >> 32)) as i64)
}

fn unix_ms(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Percebe quando alguém acerta a hora do Windows com o app aberto,
/// comparando o relógio com um contador que só anda pra frente.
pub struct JumpDetector {
    wall_ms: i64,
    steady: Instant,
}

/// Mudança de hora que conta como acerto do relógio.
const JUMP_MS: i64 = 30_000;

impl Default for JumpDetector {
    fn default() -> Self {
        Self {
            wall_ms: unix_ms(SystemTime::now()),
            steady: Instant::now(),
        }
    }
}

impl JumpDetector {
    /// Devolve quantos segundos o relógio pulou desde a última chamada, se
    /// foi um pulo de verdade.
    pub fn check(&mut self) -> Option<i64> {
        self.check_at(unix_ms(SystemTime::now()), Instant::now())
    }

    fn check_at(&mut self, wall_ms: i64, steady: Instant) -> Option<i64> {
        let passed = steady.duration_since(self.steady).as_millis() as i64;
        let jump = wall_ms - self.wall_ms - passed;
        self.wall_ms = wall_ms;
        self.steady = steady;
        (jump.abs() > JUMP_MS).then_some(jump / 1000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_766_000_000_000;

    /// Resposta de um servidor com a hora `server_ms`, pra essa pergunta.
    fn reply(request: &[u8], server_ms: i64) -> [u8; PACKET] {
        let mut packet = [0u8; PACKET];
        packet[0] = 0b00_100_100;
        packet[1] = 1;
        packet[24..32].copy_from_slice(&request[40..48]);
        packet[32..40].copy_from_slice(&to_ntp(server_ms));
        packet[40..48].copy_from_slice(&to_ntp(server_ms));
        packet
    }

    #[test]
    fn mede_o_relogio_adiantado_e_atrasado() {
        let ask = request(NOW);
        // 100 ms de ida e volta: a resposta foi escrita no meio do caminho.
        for ahead in [0, 600_000, -600_000] {
            let answer = reply(&ask, NOW - ahead + 50);
            let got = offset_ms(&ask, &answer, NOW, NOW + 100).unwrap();
            assert!((got - ahead).abs() <= 2, "{got} != {ahead}");
        }
    }

    #[test]
    fn resposta_de_outra_pergunta_nao_vale() {
        let ask = request(NOW);
        let other = reply(&request(NOW + 5), NOW);
        assert_eq!(offset_ms(&ask, &other, NOW, NOW), None);
        assert_eq!(offset_ms(&ask, &[0; 10], NOW, NOW), None);
        // Servidor dizendo que não sabe a hora (estrato 0).
        let mut unsure = reply(&ask, NOW);
        unsure[1] = 0;
        assert_eq!(offset_ms(&ask, &unsure, NOW, NOW), None);
    }

    #[test]
    fn ate_um_minuto_de_diferenca_esta_certo() {
        assert_eq!(state(0), CheckState::Ok);
        assert_eq!(state(-60), CheckState::Ok);
        assert_eq!(state(61), CheckState::Failed);
        assert_eq!(state(-3600), CheckState::Failed);
    }

    #[test]
    fn percebe_quando_a_hora_e_acertada() {
        let start = Instant::now();
        let mut detector = JumpDetector {
            wall_ms: NOW,
            steady: start,
        };
        let five = start + Duration::from_secs(5);
        assert_eq!(detector.check_at(NOW + 5_000, five), None);
        let ten = start + Duration::from_secs(10);
        assert_eq!(detector.check_at(NOW + 10_000 - 600_000, ten), Some(-600));
        // Depois do acerto, segue a vida.
        let fifteen = start + Duration::from_secs(15);
        assert_eq!(detector.check_at(NOW + 15_000 - 600_000, fifteen), None);
    }
}
