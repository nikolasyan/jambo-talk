//! Teste de fumaça da rede: liga dois nós no mesmo PC, com um código de grupo
//! novo, e espera um enxergar o outro pela DHT.
//!
//! ```text
//! cargo run -p jambo-core --example dois_nos
//! ```
//!
//! Precisa de internet. Leva de alguns segundos a um minuto.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jambo_core::{CoreEvent, Node, NodeConfig};

#[tokio::main]
async fn main() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let code = format!("teste-dois-nos-{stamp}");
    let base = std::env::temp_dir().join(format!("jambo-dois-nos-{stamp}"));

    let (ana, mut ana_events) = Node::start(NodeConfig {
        data_dir: base.join("ana"),
        group_code: code.clone(),
    })
    .await
    .expect("nó da Ana");
    let (beto, _beto_events) = Node::start(NodeConfig {
        data_dir: base.join("beto"),
        group_code: code,
    })
    .await
    .expect("nó do Beto");

    ana.save_profile("Ana".into(), None).await.unwrap();
    beto.save_profile("Beto".into(), None).await.unwrap();
    beto.join_channel("Geral".into()).await.unwrap();
    println!(
        "Ana {} e Beto {} ligados. Procurando...",
        ana.id(),
        beto.id()
    );

    let start = Instant::now();
    let deadline = Duration::from_secs(90);
    while start.elapsed() < deadline {
        let event = tokio::time::timeout(Duration::from_secs(5), ana_events.recv()).await;
        if let Ok(Some(CoreEvent::Presence(members))) = event {
            if let Some(b) = members.iter().find(|m| m.id == beto.id() && m.online) {
                println!(
                    "OK em {:.1}s: Ana vê {} online, no canal {:?}",
                    start.elapsed().as_secs_f32(),
                    b.name,
                    b.channel
                );
                ana.shutdown().await;
                beto.shutdown().await;
                return;
            }
        }
    }
    eprintln!("Não se acharam em {}s.", deadline.as_secs());
    std::process::exit(1);
}
