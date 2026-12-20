//! Os testes do diagnóstico: hora do PC, servidor de reserva e DHT.

use std::{sync::Arc, time::Duration};

use super::{inner::Inner, network};
use crate::{clock, error::CoreError, views::CheckState};

/// Quanto esperar o servidor de reserva responder no diagnóstico.
const RELAY_CHECK_SECS: u64 = 15;

/// Quanto esperar a DHT responder no diagnóstico. No Windows o cliente às
/// vezes leva mais de 20 s só pra começar (resolvendo os nós de entrada).
const DHT_CHECK_SECS: u64 = 45;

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
pub(super) async fn check_relay(inner: Arc<Inner>) {
    inner.update_report(|r| r.relay = CheckState::Pending);
    let online = tokio::time::timeout(
        Duration::from_secs(RELAY_CHECK_SECS),
        inner.endpoint.online(),
    )
    .await;
    let url = inner
        .endpoint
        .addr()
        .relay_urls()
        .next()
        .map(|u| u.to_string());
    inner.update_report(|r| {
        r.relay = if online.is_ok() {
            CheckState::Ok
        } else {
            CheckState::Failed
        };
        r.relay_url = url;
        tracing::info!(estado = ?r.relay, servidor = ?r.relay_url, "teste do servidor de reserva");
    });
}

/// Testa se a DHT do BitTorrent responde nesta rede, com um cliente à parte.
/// Se não responder, o provável é firewall, roteador ou provedor barrando
/// UDP.
pub(super) async fn check_dht(inner: Arc<Inner>) {
    inner.update_report(|r| r.dht = CheckState::Pending);
    let result = tokio::time::timeout(Duration::from_secs(DHT_CHECK_SECS), async {
        let dht = mainline::Dht::client().map_err(network)?.as_async();
        let ok = dht.bootstrapped().await;
        let nodes = dht.to_bootstrap().await.len();
        Ok::<_, CoreError>((ok, nodes))
    })
    .await;
    inner.update_report(|r| match result {
        Ok(Ok((true, nodes))) if nodes > 0 => {
            r.dht = CheckState::Ok;
            r.dht_nodes = nodes as u32;
        }
        Ok(Ok((_, nodes))) => {
            r.dht = CheckState::Failed;
            r.dht_nodes = nodes as u32;
        }
        Ok(Err(err)) => {
            r.dht = CheckState::Failed;
            r.dht_nodes = 0;
            r.last_error = Some(err.to_string());
        }
        Err(_) => {
            r.dht = CheckState::Failed;
            r.dht_nodes = 0;
        }
    });
    let report = inner.report.lock().unwrap().clone();
    tracing::info!(estado = ?report.dht, nos = report.dht_nodes, "teste da DHT");
}
