//! A porta nova (ADR 0029). Aqui o caminho direto de sempre está cortado, e só a porta nova de quem
//! o teste escolher alcança o outro PC. O roteador de verdade foi provado fora daqui.

use super::*;
use crate::media::{
    relay_sim::Limits,
    side::{visitor, Opener, ALPN as SIDE_ALPN},
};

const FAR: Limits = Limits {
    bps: 1_000_000_000,
    delay: Duration::from_millis(60),
};

fn hasty() -> Timing {
    Timing {
        detour: Duration::from_secs(1),
        between: Duration::from_secs(1),
        seeking: Duration::from_secs(3),
        ..Timing::default()
    }
}

/// Abre portas que o outro PC alcança (`Some`: o endereço dele é deste tipo) ou não.
fn opener(reach: Option<&'static str>) -> Opener {
    Opener::new(move |relay| async move {
        let mut side = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::custom([relay]))
            .transport_config(transport_config())
            .clear_ip_transports();
        if let Some(bind) = reach {
            side = side.bind_addr(bind).unwrap();
        }
        let side = side.bind().await.unwrap();
        side.online().await;
        for at in side.bound_sockets() {
            side.add_external_addr(at).await;
        }
        Some(side)
    })
}

/// Dois presos no intermediário. A porta de cada um alcança o outro?
async fn stuck(reach: [Option<bool>; 2]) -> (Pc, Pc, Relay) {
    let relay = Relay::open(FAR);
    let [a, b] = keys();
    let door = |reach: Option<bool>, there| reach.map(|yes| opener(yes.then_some(there)));
    let config = transport_config;
    let ana = Pc::open_full(a, V4, hasty(), config(), Some(&relay), door(reach[0], V6)).await;
    let beto = Pc::open_full(b, V6, hasty(), config(), Some(&relay), door(reach[1], V4)).await;
    for (me, other) in [(&ana, &beto), (&beto, &ana)] {
        other.endpoint.online().await;
        let addr = EndpointAddr::new(other.endpoint.id()).with_relay_url(relay.url());
        me.lookup.add_endpoint_info(addr);
    }
    together(&ana, &beto).await;
    both_hear(&ana, &beto).await;
    (ana, beto, relay)
}

fn direct(ana: &Pc, beto: &Pc) -> bool {
    [(ana, beto), (beto, ana)]
        .iter()
        .all(|(me, other)| me.link(other).is_some_and(|l| l.state == LinkState::Direct))
}

fn sides(pc: &Pc) -> usize {
    pc.media.shared.sides.lock().unwrap().len()
}

async fn goes_direct(reach: [bool; 2]) {
    let (ana, beto, _relay) = stuck(reach.map(Some)).await;
    wait(
        "ir pro direto pela porta nova",
        Duration::from_secs(25),
        || direct(&ana, &beto),
    )
    .await;
    both_hear(&ana, &beto).await;
    let link = ana.link_now(&beto);
    assert_eq!(
        link.key(),
        *beto.endpoint.id().as_bytes(),
        "é a mesma pessoa"
    );
    // Nada pode puxar a conversa de volta pro caminho antigo.
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(direct(&ana, &beto));
    assert!(
        Arc::ptr_eq(&link, &ana.link_now(&beto)),
        "trocou de conexão"
    );
    both_hear(&ana, &beto).await;
    assert!(ana.downs().is_empty() && beto.downs().is_empty());
    assert_eq!(
        sides(&ana) + sides(&beto),
        1,
        "só a porta em uso fica aberta"
    );

    // Saiu do canal: a porta fecha.
    ana.enter(None);
    beto.see(&ana.id(), true, None);
    wait("a porta fechar", PATIENCE, || {
        sides(&ana) + sides(&beto) == 0
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_porta_nova_de_quem_decide_leva_a_conversa_pro_direto() {
    goes_direct([true, false]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn se_a_de_um_lado_nao_serve_a_do_outro_leva() {
    goes_direct([false, true]).await;
}

/// Não deu em nenhum lado: a conversa segue como estava, sem cair nem trocar de conexão.
#[tokio::test(flavor = "multi_thread")]
async fn porta_nova_que_nao_serve_nao_mexe_na_conversa() {
    let (ana, beto, _relay) = stuck([Some(false); 2]).await;
    let link = ana.link_now(&beto);
    let tried = |pc: &Pc| sides(pc) > 0;
    wait("ana abrir uma porta", PATIENCE, || tried(&ana)).await;
    wait("beto abrir uma porta", PATIENCE, || tried(&beto)).await;
    both_hear(&ana, &beto).await;
    assert!(Arc::ptr_eq(&link, &ana.link_now(&beto)));
    assert!(link.numbers().relayed);
    assert!(ana.downs().is_empty() && beto.downs().is_empty());
    wait("as portas fecharem", Duration::from_secs(20), || {
        sides(&ana) + sides(&beto) == 0
    })
    .await;
}

/// Com quem está numa versão sem isso, ninguém abre porta à toa.
#[tokio::test(flavor = "multi_thread")]
async fn com_uma_versao_antiga_nao_abre_porta() {
    let (ana, beto, _relay) = stuck([Some(true), None]).await;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        assert_eq!(sides(&ana) + sides(&beto), 0);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    both_hear(&ana, &beto).await;
    assert!(ana.downs().is_empty() && beto.downs().is_empty());
}

/// Quem não é a pessoa bate e fica de fora, e a pessoa ainda entra.
#[tokio::test(flavor = "multi_thread")]
async fn na_porta_nova_so_entra_a_pessoa_certa() {
    let [stranger, friend] = keys();
    let (side, _) = endpoint(SecretKey::generate(), V4, transport_config(), None).await;
    side.set_alpns(vec![SIDE_ALPN.to_vec()]);
    let door = EndpointAddr::new(side.id()).with_ip_addr(side.bound_sockets()[0]);
    let key = *friend.public().as_bytes();
    let host = side.clone();
    let guest = tokio::spawn(async move { visitor(&host, key).await });
    let (other, _) = endpoint(stranger, V4, transport_config(), None).await;
    let refused = other.connect(door.clone(), SIDE_ALPN).await.unwrap();
    tokio::time::timeout(PATIENCE, refused.closed())
        .await
        .expect("o estranho ficou");
    let (me, _) = endpoint(friend, V4, transport_config(), None).await;
    let _conn = me.connect(door, SIDE_ALPN).await.unwrap();
    let guest = tokio::time::timeout(PATIENCE, guest).await.unwrap();
    assert_eq!(guest.unwrap().unwrap().remote_id(), me.id());
}

/// A porta de verdade, com o servidor de reserva de verdade: abre e já sabe o próprio endereço.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "usa a internet"]
async fn a_porta_nova_abre_na_internet() {
    let me = Endpoint::bind(presets::N0).await.unwrap();
    me.online().await;
    let relay = me.addr().relay_urls().next().cloned().unwrap();
    let start = Instant::now();
    let side = crate::media::side_opener().0(relay.clone()).await.unwrap();
    println!("abriu em {:?}", start.elapsed());
    assert!(!crate::media::link::public_addresses(&side).is_empty());
    side.set_alpns(vec![SIDE_ALPN.to_vec()]);
    let door = EndpointAddr::new(side.id()).with_relay_url(relay);
    let key = *me.id().as_bytes();
    let host = side.clone();
    let guest = tokio::spawn(async move { visitor(&host, key).await });
    let _conn = me.connect(door, SIDE_ALPN).await.unwrap();
    assert!(guest.await.unwrap().is_some());
}
