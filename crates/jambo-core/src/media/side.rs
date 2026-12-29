//! Uma porta nova, só pra uma pessoa, quando a conversa com ela fica presa no servidor de reserva.
//!
//! Alguns roteadores, quando alguém de fora bate numa porta antes de ela ter chamado, passam a sair
//! por outra porta só com essa pessoa, que nunca acha o caminho. O iroh insiste sempre na mesma
//! ordem e renova o problema. Numa porta que ninguém conhece ainda, o roteador não estranha nada
//! (ADR 0029).
//!
//! Quem abre a porta conta qual é ela pela conversa que já existe, e a outra pessoa liga. Quem
//! atende bate primeiro: por isso só dá certo quando quem abre é o lado do roteador que estranha, e
//! os dois se revezam. A conversa só muda pra lá se o caminho for direto.

use std::{
    fmt,
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, Instant},
};

use iroh::{endpoint::Connection, Endpoint, EndpointAddr, PublicKey, RelayUrl, TransportAddr};

use super::{
    hub::{code, Call, Shared},
    link::Link,
};
use crate::presence::short_id;

/// O nome deste protocolo no iroh: a porta nova não atende mais nada.
pub(super) const ALPN: &[u8] = b"jambo/porta/1";

/// Fechar uma porta espera a despedida chegar, mas não segura quem está fechando o app.
const GOODBYE: Duration = Duration::from_secs(1);

const TICK: Duration = Duration::from_millis(20);

type Opening = Pin<Box<dyn Future<Output = Option<Endpoint>> + Send>>;

/// Como abrir uma porta nova que usa este servidor de reserva. Ela já volta sabendo o próprio
/// endereço público.
#[derive(Clone)]
pub(crate) struct Opener(pub(super) Arc<dyn Fn(RelayUrl) -> Opening + Send + Sync>);

impl Opener {
    pub(crate) fn new<F>(open: impl Fn(RelayUrl) -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = Option<Endpoint>> + Send + 'static,
    {
        Self(Arc::new(move |relay| Box::pin(open(relay))))
    }
}

impl fmt::Debug for Opener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Opener")
    }
}

/// A conversa por esta conexão vai de um PC pro outro?
pub(super) fn is_direct(conn: &Connection) -> bool {
    let paths = conn.paths();
    let direct = paths.iter().any(|p| p.is_selected() && !p.is_relay());
    direct
}

async fn until_direct(conn: &Connection, limit: Duration) -> bool {
    let start = Instant::now();
    while !is_direct(conn) {
        if start.elapsed() >= limit || conn.close_reason().is_some() {
            return false;
        }
        tokio::time::sleep(TICK).await;
    }
    true
}

/// Abre uma porta e espera a pessoa ligar nela. Fica aberta enquanto a conexão durar.
pub(super) async fn host(shared: Arc<Shared>, link: Arc<Link>, time: u32) {
    let start = Instant::now();
    let Some(opener) = shared.opener.clone() else {
        return;
    };
    let Some(relay) = shared.endpoint.addr().relay_urls().next().cloned() else {
        return;
    };
    let Some(side) = (opener.0)(relay).await else {
        tracing::warn!(com = %short_id(&link.who), "não consegui abrir uma porta nova");
        return;
    };
    side.set_alpns(vec![ALPN.to_vec()]);
    shared.keep_side(&side);
    link.say_side(*side.id().as_bytes());
    let conn = tokio::select! {
        conn = tokio::time::timeout(shared.timing.dial, visitor(&side, link.key())) => {
            conn.ok().flatten()
        }
        // A conversa já mudou de conexão, ou a pessoa saiu: esta porta não serve mais.
        _ = link.conn.closed() => None,
    };
    let mut found = false;
    if let Some(conn) = conn {
        // Quem ligou só se apresenta se o caminho for direto. Senão, fecha.
        shared.hand(&link.key(), Call::side(conn.clone(), false));
        found = until_direct(&conn, shared.timing.seeking).await;
        note(&link, time, true, found, start);
        conn.closed().await;
    } else {
        note(&link, time, true, found, start);
    }
    let _ = tokio::time::timeout(GOODBYE, side.close()).await;
    shared.drop_side(&side);
}

/// A primeira ligação da pessoa certa. O iroh garante de quem é a chave.
pub(super) async fn visitor(side: &Endpoint, key: [u8; 32]) -> Option<Connection> {
    loop {
        let Ok(conn) = side.accept().await?.await else {
            continue;
        };
        if *conn.remote_id().as_bytes() == key {
            return Some(conn);
        }
        conn.close(code::NOT_SEEN.into(), b"");
    }
}

/// A pessoa abriu uma porta nova: liga nela e, se for direto, leva a conversa pra lá.
pub(super) async fn visit(shared: Arc<Shared>, link: Arc<Link>, side: [u8; 32]) {
    let start = Instant::now();
    let Ok(side) = PublicKey::from_bytes(&side) else {
        return;
    };
    // Ela usa o mesmo servidor de reserva por onde a conversa passa. Assim ninguém manda este PC
    // ligar num endereço qualquer.
    let relay = link
        .conn
        .paths()
        .iter()
        .find_map(|p| match p.remote_addr() {
            TransportAddr::Relay(url) => Some(url.clone()),
            _ => None,
        });
    let Some(relay) = relay else {
        return;
    };
    let door = EndpointAddr::new(side).with_relay_url(relay);
    let call = shared.endpoint.connect(door, ALPN);
    let Ok(Ok(conn)) = tokio::time::timeout(shared.timing.dial, call).await else {
        note(&link, 0, false, false, start);
        return;
    };
    let found = until_direct(&conn, shared.timing.seeking).await;
    note(&link, 0, false, found, start);
    if found && link.numbers().relayed {
        shared.hand(&link.key(), Call::side(conn, true));
    } else {
        conn.close(code::DUPLICATE.into(), b"");
    }
}

fn note(link: &Link, time: u32, mine: bool, found: bool, start: Instant) {
    tracing::info!(
        com = %short_id(&link.who),
        vez = time,
        minha = mine,
        achou = found,
        ms = start.elapsed().as_millis() as u64,
        "tentei por uma porta nova"
    );
}

impl Shared {
    fn keep_side(&self, side: &Endpoint) {
        self.sides.lock().unwrap().insert(side.id(), side.clone());
    }

    fn drop_side(&self, side: &Endpoint) {
        self.sides.lock().unwrap().remove(&side.id());
    }

    /// O app está fechando: espera a despedida sair também por estas portas.
    pub(super) async fn close_sides(&self) {
        let sides: Vec<Endpoint> = self
            .sides
            .lock()
            .unwrap()
            .drain()
            .map(|(_, side)| side)
            .collect();
        let mut all = tokio::task::JoinSet::new();
        for side in sides {
            all.spawn(async move { side.close().await });
        }
        let _ =
            tokio::time::timeout(GOODBYE, async { while all.join_next().await.is_some() {} }).await;
    }
}
