//! Os laços que mantêm o PC no grupo: entrar, ouvir, insistir e anunciar.

use std::{
    sync::{atomic::Ordering, Arc, Weak},
    time::{Duration, Instant},
};

use distributed_topic_tracker::{
    AutoDiscoveryGossip, Config, GossipReceiver, GossipSender, RecordPublisher, TopicId,
};

use tokio::time::MissedTickBehavior;

use super::{inner::Inner, network};
use crate::{
    clock::JumpDetector,
    config::{self, HEARTBEAT_SECS, PROFILE_EVERY_N_HEARTBEATS, RETRY_MAX_SECS, RETRY_MIN_SECS},
    error::Result,
    media,
    neighbors::{next_step, Neighbors, Step},
    parts::PART_EVERY_MS,
    presence::short_id,
    views::{CheckState, NetStatus},
};

/// De quanto em quanto tempo, sem ninguém conectado, tentar falar direto
/// com quem já apareceu antes.
const KNOWN_PEERS_EVERY_SECS: u64 = 20;

/// Quanto esperar o endereço público deste PC antes de procurar o grupo.
const MY_ADDRESS_WAIT: Duration = Duration::from_secs(3);

/// Entra no tópico do grupo, com a DHT procurando os outros em segundo plano.
async fn join_group(inner: &Inner, code: &str) -> Result<(GossipSender, GossipReceiver)> {
    #[cfg(any(test, feature = "lab"))]
    if let Some(lab) = &inner.lab {
        let topic = TopicId::new(config::topic_name(code)).hash();
        let topic = inner
            .gossip
            .subscribe(topic.into(), lab.others(inner.endpoint.id()))
            .await
            .map_err(network)?;
        let (sender, receiver) = topic.split();
        return Ok((
            GossipSender::new(sender, Default::default()),
            GossipReceiver::new(receiver, Default::default()),
        ));
    }
    let signing_key = ed25519_dalek::SigningKey::from_bytes(&inner.key.to_bytes());
    let publisher = RecordPublisher::new(
        TopicId::new(config::topic_name(code)),
        signing_key,
        None,
        code.as_bytes().to_vec(),
        Config::default(),
    );
    let topic = inner
        .gossip
        .subscribe_and_join_with_auto_discovery_no_wait(publisher)
        .await
        .map_err(network)?;
    // O sender e o receiver seguram o tópico vivo enquanto existirem.
    topic.split().await.map_err(network)
}

/// Mantém o PC no grupo: entra, fica ouvindo e, se cair, entra de novo.
pub(super) async fn connect_loop(inner: Arc<Inner>) {
    let mut backoff = RETRY_MIN_SECS;
    #[cfg(any(test, feature = "lab"))]
    let online = inner.lab.is_none();
    #[cfg(not(any(test, feature = "lab")))]
    let online = true;
    if online {
        media::know_my_address(&inner.endpoint, MY_ADDRESS_WAIT).await;
    }
    loop {
        if inner.is_closed() {
            break;
        }
        // Sem código ainda: espera a pessoa digitar na tela de entrada.
        let code = inner.group_code.lock().unwrap().clone();
        let Some(code) = code else {
            tokio::select! {
                _ = inner.code_changed.notified() => {}
                _ = inner.wake.notified() => {}
            }
            continue;
        };
        match join_group(&inner, &code).await {
            Ok((sender, receiver)) => {
                *inner.sender.lock().unwrap() = Some(sender.clone());
                inner.update_report(|r| {
                    r.status = NetStatus::Searching;
                    r.retry_in_secs = None;
                });
                inner.announce(false).await;

                let started = Instant::now();
                let helper = tokio::spawn(known_peers_loop(inner.clone(), sender));
                let end = receive_loop(&inner, receiver, &code).await;
                helper.abort();

                *inner.sender.lock().unwrap() = None;
                inner.neighbors.store(0, Ordering::Relaxed);
                let reason = match end {
                    End::Closed => break,
                    End::Restart => {
                        // Trocou de grupo ou pediu pra tentar de novo:
                        // entra na hora.
                        backoff = RETRY_MIN_SECS;
                        continue;
                    }
                    End::Failed(reason) => reason,
                };
                tracing::warn!("a conexão com o grupo caiu: {reason}");
                inner.update_report(|r| r.last_error = Some(reason));
                // Se ficou de pé um tempo, a próxima tentativa volta a ser rápida.
                if started.elapsed() > Duration::from_secs(RETRY_MAX_SECS * 2) {
                    backoff = RETRY_MIN_SECS;
                }
            }
            Err(err) => {
                tracing::warn!("não consegui entrar no grupo: {err}");
                inner.update_report(|r| r.last_error = Some(err.to_string()));
            }
        }

        // Espera antes de tentar de novo, contando os segundos pro front.
        inner.set_status(NetStatus::Offline);
        let mut remaining = backoff;
        while remaining > 0 && !inner.is_closed() {
            inner.update_report(|r| r.retry_in_secs = Some(remaining as u32));
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(1)) => remaining -= 1,
                _ = inner.wake.notified() => remaining = 0,
                _ = inner.code_changed.notified() => remaining = 0,
            }
        }
        inner.update_report(|r| r.reconnects += 1);
        backoff = (backoff * 2).min(RETRY_MAX_SECS);
    }
}

/// Por que parou de ouvir o grupo.
pub(super) enum End {
    /// O app está fechando.
    Closed,
    /// A pessoa trocou o código do grupo ou a busca foi recomeçada.
    Restart,
    /// O tópico caiu, com o motivo.
    Failed(String),
}

/// Ouve o grupo até o tópico fechar ou o código mudar. Atrasar a leitura não
/// derruba nada: relê os vizinhos e segue.
///
/// `code` é o do grupo deste tópico.
pub(super) async fn receive_loop(
    inner: &Arc<Inner>,
    mut receiver: GossipReceiver,
    code: &str,
) -> End {
    let mut neighbors = Neighbors::default();
    loop {
        if inner.is_closed() {
            return End::Closed;
        }
        let event = tokio::select! {
            event = receiver.next() => event,
            _ = inner.code_changed.notified() => return End::Restart,
            _ = inner.wake.notified() => {
                if inner.is_closed() {
                    return End::Closed;
                }
                return End::Restart;
            }
        };
        match next_step(event) {
            Step::Message(message) => {
                inner.on_message(&message.content, code);
            }
            Step::Up(peer) => {
                tracing::info!(peer = %short_id(&peer.to_z32()), "amigo conectado");
                neighbors.up(peer);
                inner.set_neighbors(&neighbors);
                inner.greet([peer].iter()).await;
            }
            Step::Down(peer) => {
                tracing::info!(peer = %short_id(&peer.to_z32()), "amigo desconectado");
                neighbors.down(&peer);
                inner.set_neighbors(&neighbors);
            }
            Step::Resync => match receiver.neighbors().await {
                Ok(current) => {
                    let someone_new = neighbors.resync(current);
                    tracing::warn!(
                        vizinhos = neighbors.len(),
                        "a leitura do gossip atrasou e alguns eventos se perderam"
                    );
                    inner.set_neighbors(&neighbors);
                    if someone_new {
                        inner.greet(neighbors.iter()).await;
                    }
                }
                // O gossip parou: o próximo `next` devolve o canal fechado.
                Err(err) => tracing::debug!("não consegui reler os vizinhos: {err}"),
            },
            Step::Ignore => {}
            Step::Stop(reason) => return End::Failed(reason),
        }
    }
}

/// Enquanto ninguém está conectado, tenta falar direto com quem já apareceu
/// antes. O iroh acha o endereço deles pelo id, sem precisar da DHT.
async fn known_peers_loop(inner: Arc<Inner>, sender: GossipSender) {
    loop {
        if inner.neighbors.load(Ordering::Relaxed) == 0 {
            let peers = inner.known_peers();
            if !peers.is_empty() {
                tracing::debug!("tentando {} amigos conhecidos direto", peers.len());
                if let Err(err) = sender.join_peers(peers, Some(8)).await {
                    tracing::debug!("não consegui chamar os conhecidos: {err}");
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(KNOWN_PEERS_EVERY_SECS)).await;
    }
}

/// Manda e pede o que é grande demais pra ir de uma vez, devagar ([`crate::parts`]).
pub(super) async fn parts_loop(inner: Weak<Inner>) {
    let mut ticker = tokio::time::interval(Duration::from_millis(PART_EVERY_MS));
    // Atrasado, segue no ritmo: recuperar o atraso mandaria tudo de uma vez.
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        ticker.tick().await;
        let Some(inner) = inner.upgrade().filter(|inner| !inner.is_closed()) else {
            break;
        };
        for message in inner.next_parts() {
            inner.broadcast(&message).await;
        }
    }
}

pub(super) async fn heartbeat_loop(inner: Arc<Inner>) {
    let mut ticker = tokio::time::interval(Duration::from_secs(HEARTBEAT_SECS));
    let mut tick: u64 = 0;
    let mut clock = JumpDetector::default();
    loop {
        ticker.tick().await;
        if inner.is_closed() || Arc::strong_count(&inner) == 1 {
            break;
        }
        tick += 1;
        let full = tick % PROFILE_EVERY_N_HEARTBEATS == 1;
        inner.announce(full && inner.someone_cannot_ask()).await;
        if full {
            inner.announce_group().await;
            inner.announce_sounds().await;
            if inner.group_unsaved.load(Ordering::Relaxed) {
                inner.save_group();
            }
            if inner.sounds_unsaved.load(Ordering::Relaxed) {
                inner.save_sounds();
            }
        }
        let expired = inner.book.lock().unwrap().expire(inner.steady_ms());
        if expired {
            inner.emit_presence();
        }
        if let Some(secs) = clock.check() {
            tracing::info!(segundos = secs, "a hora do PC mudou");
            inner.update_report(|r| {
                r.clock = CheckState::Pending;
                r.clock_offset_secs = None;
            });
            inner.check_clock.notify_one();
            inner.search_again("a hora do PC mudou");
        }
    }
}
