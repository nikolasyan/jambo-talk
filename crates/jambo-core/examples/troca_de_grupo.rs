//! Teste da busca com o app aberto: a Ana fica no grupo, e o Beto erra o
//! código, cai num grupo vazio, volta pro código certo e acha a Ana sem
//! reabrir nada. No meio, pede "tentar de novo" e digita o mesmo código duas
//! vezes. Também mostra o teste do relógio do PC.
//!
//! ```text
//! cargo run -p jambo-core --example troca_de_grupo
//! ```
//!
//! Precisa de internet. Leva até uns 2 minutos.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jambo_core::{CheckState, Node, NodeConfig};

/// Espera até o Beto ver a Ana online (ou o tempo acabar).
async fn sees(beto: &Node, ana: &Node, limit: Duration) -> Option<f32> {
    let start = Instant::now();
    while start.elapsed() < limit {
        if beto.members().iter().any(|m| m.id == ana.id() && m.online) {
            return Some(start.elapsed().as_secs_f32());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    None
}

fn fail(message: &str) -> ! {
    eprintln!("FALHOU: {message}");
    std::process::exit(1);
}

#[tokio::main]
async fn main() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let code = format!("teste-troca-{stamp}");
    let wrong = format!("{code}-xyz");
    let base = std::env::temp_dir().join(format!("jambo-troca-{stamp}"));

    let start = |name: &'static str| {
        let dir = base.join(name);
        async move {
            let (node, mut events) = Node::start(NodeConfig::new(dir)).await.expect("nó");
            // Ninguém lê os eventos aqui: só esvazia o canal.
            tokio::spawn(async move { while events.recv().await.is_some() {} });
            node.save_profile(name.into(), None).await.unwrap();
            node
        }
    };
    let ana = start("Ana").await;
    let beto = start("Beto").await;
    ana.set_group_code(code.clone()).await.unwrap();

    beto.set_group_code(wrong).await.unwrap();
    if sees(&beto, &ana, Duration::from_secs(20)).await.is_some() {
        fail("o Beto viu a Ana com o código errado");
    }
    println!("OK: com o código errado, o Beto fica sozinho");

    beto.recheck();
    tokio::time::sleep(Duration::from_secs(2)).await;
    beto.set_group_code(code.clone()).await.unwrap();
    // O mesmo código de novo: recomeça a busca, sem dar erro.
    tokio::time::sleep(Duration::from_secs(2)).await;
    beto.set_group_code(code).await.unwrap();
    match sees(&beto, &ana, Duration::from_secs(120)).await {
        Some(secs) => println!("OK em {secs:.1}s: de volta ao código certo, o Beto achou a Ana"),
        None => fail("o Beto não achou a Ana depois de voltar pro código certo"),
    }

    // Com gente conectada, "tentar de novo" não pode derrubar ninguém.
    beto.recheck();
    tokio::time::sleep(Duration::from_secs(8)).await;
    if beto.report().neighbors == 0 {
        fail("tentar de novo derrubou a conexão que já estava boa");
    }
    println!("OK: tentar de novo não derruba quem está conectado");

    let report = beto.report();
    match (report.clock, report.clock_offset_secs) {
        (CheckState::Pending, _) | (_, None) => println!("Relógio: nenhum servidor respondeu"),
        (state, Some(secs)) => println!("Relógio: {state:?}, diferença de {secs}s"),
    }
    ana.shutdown().await;
    beto.shutdown().await;
}
