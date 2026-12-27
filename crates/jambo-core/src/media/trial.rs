//! A prova de um caminho direto: bater no endereço da pessoa e ver o que volta e o que chega dela.
//!
//! Não muda a conversa. É o que o registro precisa pra dizer por que dois PCs não se acham: o iroh
//! só conta que procurou.

use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

use iroh::{endpoint::ConnectError, Endpoint, EndpointAddr, SecretKey};

use super::ALPN;
use crate::{door::Leftovers, presence::short_id};

/// Por quanto tempo bater. A batida sai em 0, 1 e 3 s, e a última precisa de tempo pra voltar.
const KNOCK_FOR: Duration = Duration::from_secs(6);

/// O que chegou direto dos endereços da pessoa durante a prova.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Arrived {
    Nothing,
    /// Do endereço dela, mas por outra porta: o roteador dela troca de porta conforme o destino.
    OtherPort,
    SamePort,
}

/// O resultado de uma prova. `None`: a pessoa não tem endereço desse tipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Trial {
    /// Ela atendeu no endereço IPv4 dela?
    pub(super) v4: Option<bool>,
    pub(super) v6: Option<bool>,
    pub(super) arrived: Arrived,
}

/// Bate nos endereços `at` de uma pessoa e registra o que deu. `asked`: foi ela quem pediu.
pub(super) async fn run(
    endpoint: Endpoint,
    door: Leftovers,
    who: &str,
    at: Vec<SocketAddr>,
    asked: bool,
) -> Trial {
    let start = Instant::now();
    let (v4, v6): (Vec<_>, Vec<_>) = at
        .iter()
        .copied()
        .partition(|at| at.ip().to_canonical().is_ipv4());
    let (counted_v4, counted_v6) = (v4.len(), v6.len());
    // Vai até o fim mesmo que ela atenda logo: a batida dela pode chegar depois da resposta.
    let (v4, v6, ()) = tokio::join!(
        answers(&endpoint, v4),
        answers(&endpoint, v6),
        tokio::time::sleep(KNOCK_FOR)
    );
    let trial = Trial {
        v4,
        v6,
        arrived: arrived(&door.since(start), &at),
    };
    tracing::info!(
        com = %short_id(who),
        a_pedido = asked,
        // Quantos endereços ela tem de cada tipo, e se algum atendeu. Sem dizer quais são.
        ipv4_dela = counted_v4,
        ipv4_atendeu = ?trial.v4,
        ipv6_dela = counted_v6,
        ipv6_atendeu = ?trial.v6,
        chegou_dela = ?trial.arrived,
        "bati direto"
    );
    trial
}

/// Alguém atende nesses endereços?
///
/// Pra quem já está no servidor de reserva, o iroh só manda por ele. Ligar pra alguém que não
/// existe, no endereço dela, sai direto e pela mesma porta. O PC dela responde, e a ligação acaba
/// porque a identidade não é a que se pediu: esse erro é a prova de que foi e voltou.
async fn answers(endpoint: &Endpoint, at: Vec<SocketAddr>) -> Option<bool> {
    if at.is_empty() {
        return None;
    }
    let nobody = SecretKey::generate().public();
    let door = at
        .into_iter()
        .fold(EndpointAddr::new(nobody), EndpointAddr::with_ip_addr);
    let call = tokio::time::timeout(KNOCK_FOR, endpoint.connect(door, ALPN)).await;
    Some(match call {
        // Ninguém respondeu, ou nem deu pra bater.
        Err(_) | Ok(Err(ConnectError::Connect { .. })) => false,
        Ok(_) => true,
    })
}

fn arrived(came: &[SocketAddr], hers: &[SocketAddr]) -> Arrived {
    let plain = |at: &SocketAddr| SocketAddr::new(at.ip().to_canonical(), at.port());
    let hers: Vec<_> = hers.iter().map(plain).collect();
    let came = came.iter().map(plain);
    came.fold(Arrived::Nothing, |best, at| {
        if best == Arrived::SamePort || hers.contains(&at) {
            Arrived::SamePort
        } else if hers.iter().any(|hers| hers.ip() == at.ip()) {
            Arrived::OtherPort
        } else {
            best
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diz_se_veio_pela_porta_combinada_por_outra_ou_se_nao_veio() {
        let at = |s: &str| s.parse::<SocketAddr>().unwrap();
        let hers = [at("203.0.113.9:4000"), at("[2001:db8::1]:4000")];
        for (came, expected) in [
            (vec![], Arrived::Nothing),
            (vec![at("198.51.100.1:4000")], Arrived::Nothing),
            (vec![at("203.0.113.9:4001")], Arrived::OtherPort),
            (vec![at("[::ffff:203.0.113.9]:4000")], Arrived::SamePort),
            (
                vec![at("[2001:db8::1]:4000"), at("203.0.113.9:4001")],
                Arrived::SamePort,
            ),
        ] {
            assert_eq!(arrived(&came, &hers), expected, "{came:?}");
        }
    }
}
