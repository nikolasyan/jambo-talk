//! Teste de fumaça da rede: liga dois nós no mesmo PC, com um código de grupo
//! novo, espera um enxergar o outro pela DHT e confere que um canal criado
//! pela Ana chega no Beto.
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
        group_code: Some(code.clone()),
    })
    .await
    .expect("nó da Ana");
    let (beto, mut beto_events) = Node::start(NodeConfig {
        data_dir: base.join("beto"),
        group_code: Some(code),
    })
    .await
    .expect("nó do Beto");

    ana.save_profile("Ana".into(), None).await.unwrap();
    beto.save_profile("Beto".into(), None).await.unwrap();
    beto.join_channel(jambo_core::channels::GENERAL_ID.into())
        .await
        .unwrap();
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
                let id = ana.create_channel("Jogatina".into()).await.unwrap();
                let synced = Instant::now();
                while synced.elapsed() < Duration::from_secs(30) {
                    let event =
                        tokio::time::timeout(Duration::from_secs(5), beto_events.recv()).await;
                    if let Ok(Some(CoreEvent::Group(group))) = event {
                        if group.channels.iter().any(|c| c.id == id) {
                            println!(
                                "OK em {:.1}s: Beto recebeu o canal Jogatina criado pela Ana",
                                synced.elapsed().as_secs_f32()
                            );
                            ana.shutdown().await;
                            beto.shutdown().await;
                            return;
                        }
                    }
                }
                eprintln!("O canal criado pela Ana não chegou no Beto.");
                std::process::exit(1);
            }
        }
    }
    eprintln!("Não se acharam em {}s.", deadline.as_secs());
    std::process::exit(1);
}
