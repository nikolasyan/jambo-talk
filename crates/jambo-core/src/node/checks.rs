//! Os testes do diagnóstico: hora do PC, servidor de reserva e DHT.

use std::{
    future::Future,
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

use super::{inner::Inner, network};
use crate::{clock, error::Result, views::CheckState};

/// Quanto esperar o servidor de reserva responder no diagnóstico.
const RELAY_CHECK_SECS: u64 = 15;

/// Quanto esperar a DHT responder no diagnóstico. No Windows o cliente às
/// vezes leva mais de 20 s só pra começar (resolvendo os nós de entrada).
const DHT_CHECK_SECS: u64 = 45;

/// De quanto em quanto tempo olhar de novo se a DHT já tem alguém, dentro de um teste.
const DHT_LOOK: Duration = Duration::from_secs(2);

/// Quanto esperar pra repetir o teste da DHT depois de uma falha.
const DHT_RETRY: Duration = Duration::from_secs(60);

/// De quanto em quanto tempo conferir a hora do PC quando ela está certa.
const CLOCK_CHECK_SECS: u64 = 10 * 60;

/// De quanto em quanto tempo conferir a hora errada ou ainda desconhecida,
/// pra perceber logo quando a pessoa acertar.
const CLOCK_RETRY_SECS: u64 = 30;

/// Confere a hora do PC ao abrir e de tempos em tempos.
pub(super) async fn clock_loop(inner: Arc<Inner>) {
    while !inner.is_closed() {
        let offset = clock::offset_secs().await;
        if let Some(offset) = offset {
            inner.clock_checked(offset);
        } else {
            // Ficar sem resposta não muda o que já se sabe da hora.
            tracing::debug!("nenhum servidor de hora respondeu");
        }
        let wait = match inner.report.lock().unwrap().clock {
            CheckState::Ok => CLOCK_CHECK_SECS,
            _ => CLOCK_RETRY_SECS,
        };
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(wait)) => {}
            _ = inner.check_clock.notified() => {}
        }
    }
}

/// Testa se o servidor de reserva do iroh respondeu. Se respondeu, a
/// internet funciona e, no pior caso, os amigos conseguem falar por ele.
///
/// Falhou, continua tentando: no 4G ele já levou meio minuto pra responder, e o
/// diagnóstico ficava acusando uma falha que tinha passado.
pub(super) async fn check_relay(inner: Arc<Inner>) {
    let round = inner.relay_round.fetch_add(1, Ordering::Relaxed) + 1;
    let current = || !inner.is_closed() && inner.relay_round.load(Ordering::Relaxed) == round;
    inner.update_report(|r| r.relay = CheckState::Pending);
    let mut told = false;
    while current() {
        let limit = Duration::from_secs(RELAY_CHECK_SECS);
        let online = tokio::time::timeout(limit, inner.endpoint.online()).await;
        if !current() || (online.is_err() && told) {
            continue;
        }
        let url = inner.endpoint.addr();
        let url = url.relay_urls().next().map(|u| u.to_string());
        inner.update_report(|r| {
            r.relay = if online.is_ok() {
                CheckState::Ok
            } else {
                CheckState::Failed
            };
            r.relay_url = url;
            tracing::info!(estado = ?r.relay, servidor = ?r.relay_url, "teste do servidor de reserva");
        });
        if online.is_ok() {
            return;
        }
        told = true;
    }
}

/// Testa se a DHT do BitTorrent responde nesta rede, com um cliente à parte.
/// Se não responder, o provável é firewall, roteador ou provedor barrando
/// UDP. Continua tentando até responder.
pub(super) async fn check_dht(inner: Arc<Inner>) {
    let round = inner.dht_round.fetch_add(1, Ordering::Relaxed) + 1;
    let current = || !inner.is_closed() && inner.dht_round.load(Ordering::Relaxed) == round;
    inner.update_report(|r| r.dht = CheckState::Pending);
    let mut told = false;
    while current() {
        let limit = Duration::from_secs(DHT_CHECK_SECS);
        let (nodes, error) = match tokio::time::timeout(limit, ask_dht()).await {
            Ok(Ok(nodes)) => (nodes, None),
            Ok(Err(err)) => (0, Some(err.to_string())),
            Err(_) => (0, None),
        };
        if !current() {
            return;
        }
        if nodes > 0 || !told {
            inner.update_report(|r| {
                r.dht = if nodes > 0 {
                    CheckState::Ok
                } else {
                    CheckState::Failed
                };
                r.dht_nodes = nodes as u32;
                r.last_error = error.or(r.last_error.take());
                tracing::info!(estado = ?r.dht, nos = nodes, "teste da DHT");
            });
        }
        if nodes > 0 {
            return;
        }
        told = true;
        tokio::time::sleep(DHT_RETRY).await;
    }
}

/// Quantos computadores da DHT responderam. Espera até haver algum.
async fn ask_dht() -> Result<usize> {
    let dht = mainline::Dht::client().map_err(network)?.as_async();
    let look = || async { (dht.bootstrapped().await, dht.to_bootstrap().await.len()) };
    Ok(first_nodes(DHT_LOOK, look).await)
}

/// Olha até a DHT ter entrado e ter alguém na lista.
///
/// Uma olhada só dava alarme falso, e justo em rede aberta: quando a `mainline` descobre que é
/// alcançável de fora, ela troca de id e esvazia a lista pra encher de novo.
async fn first_nodes<F>(wait: Duration, mut look: impl FnMut() -> F) -> usize
where
    F: Future<Output = (bool, usize)>,
{
    loop {
        match look().await {
            (true, nodes) if nodes > 0 => return nodes,
            _ => tokio::time::sleep(wait).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_lista_vazia_por_um_instante_nao_e_falha() {
        let mut seen = [(true, 0), (false, 3), (true, 12), (true, 99)].into_iter();
        let look = || std::future::ready(seen.next().expect("devia ter parado"));
        assert_eq!(first_nodes(Duration::from_millis(1), look).await, 12);
        assert_eq!(seen.len(), 1);
    }

    #[tokio::test]
    #[ignore = "usa a internet"]
    async fn a_dht_de_verdade_responde_nesta_rede() {
        for time in 0..4 {
            let start = std::time::Instant::now();
            let limit = Duration::from_secs(DHT_CHECK_SECS);
            let nodes = tokio::time::timeout(limit, ask_dht()).await;
            println!("vez {time}: {nodes:?} em {:?}", start.elapsed());
            assert!(matches!(nodes, Ok(Ok(1..))));
        }
    }
}
