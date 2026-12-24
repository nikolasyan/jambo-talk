//! Nós de verdade conversando dentro deste PC, pra testar o programa inteiro sem internet.
//! Só existe com a feature `lab`, que fica fora do programa final.
//!
//! Tudo é o do app: disco, chave, gossip, presença e mídia. Muda só o começo: o nó escuta
//! apenas em 127.0.0.1 e acha os outros por uma lista em memória. Sem intermediário, sem DHT e
//! sem conferir a hora.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use iroh::{
    address_lookup::memory::MemoryLookup, endpoint::presets, Endpoint, EndpointAddr, PublicKey,
    RelayMode,
};
use tokio::sync::mpsc;

use crate::{
    error::{CoreError, Result},
    identity, media,
    node::{CoreEvent, Node, NodeConfig},
};

/// Uma internet de mentira: quem começa no mesmo `Lab`, com o mesmo código, se encontra.
#[derive(Debug, Clone, Default)]
pub struct Lab {
    addresses: MemoryLookup,
    ids: Arc<Mutex<HashSet<PublicKey>>>,
}

impl Lab {
    /// Como [`Node::start`], só em 127.0.0.1.
    ///
    /// Um nó pode sair com [`Node::shutdown`] e começar de novo na mesma pasta: volta com a
    /// mesma chave. Pra sumir sem se despedir, como um PC que desliga, abra o nó num `Runtime`
    /// só dele e largue o `Runtime`. Só largar o [`Node`] não o para: os laços seguem.
    pub async fn start(
        &self,
        cfg: NodeConfig,
    ) -> Result<(Node, mpsc::UnboundedReceiver<CoreEvent>)> {
        let network = |err: String| CoreError::Network(err);
        let (key, broken_key) = identity::load_or_create(&cfg.data_dir)?;
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .map_err(|err| network(err.to_string()))?
            .address_lookup(self.addresses.clone())
            .transport_config(media::transport_config())
            .secret_key(key.clone())
            .bind()
            .await
            .map_err(|err| network(err.to_string()))?;
        // Quem voltou está em outra porta: a antiga não vale mais.
        let mut here = EndpointAddr::new(endpoint.id());
        for at in endpoint.bound_sockets() {
            here = here.with_ip_addr(at);
        }
        self.addresses.set_endpoint_info(here);
        self.ids.lock().unwrap().insert(endpoint.id());
        Node::start_in_lab(cfg, key, broken_key, endpoint, self.clone())
    }

    /// Corta (ou religa) a ligação entre dois nós, nos dois sentidos: voz, vídeo e mensagens
    /// de um não chegam no outro, sem ninguém ser avisado.
    ///
    /// É igual a um cabo solto em tudo, menos numa coisa: quando um lado desiste, o outro fica
    /// sabendo na hora, e pode contar `ClosedThere` em vez de `Silent`.
    pub fn cut(&self, a: &Node, b: &Node, cut: bool) {
        for (me, other) in [(a, b), (b, a)] {
            if let Ok(other) = PublicKey::from_z32(other.id()) {
                me.media().shared().set_cut(*other.as_bytes(), cut);
            }
        }
    }

    /// Todos os outros que já começaram aqui.
    pub(crate) fn others(&self, me: PublicKey) -> Vec<PublicKey> {
        let ids = self.ids.lock().unwrap();
        ids.iter().copied().filter(|id| *id != me).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::Path,
        time::{Duration, Instant},
    };

    use super::*;
    use crate::{
        channels::GENERAL_ID,
        media::{Down, LinkState, MediaEvent, OutSound, SoundTrack, Track},
    };

    const PATIENCE: Duration = Duration::from_secs(20);

    struct Pc {
        node: Node,
        media: mpsc::UnboundedReceiver<MediaEvent>,
    }

    impl Pc {
        async fn open(lab: &Lab, dir: &Path, name: &str) -> Self {
            let mut cfg = NodeConfig::new(dir);
            cfg.group_code = Some("codigo-do-laboratorio".into());
            let (node, mut events) = lab.start(cfg).await.unwrap();
            tokio::spawn(async move { while events.recv().await.is_some() {} });
            let media = node.media().enable();
            node.save_profile(name.into(), None).await.unwrap();
            node.media().start(Track::Sound(SoundTrack::Voice));
            node.join_channel(GENERAL_ID.into()).await.unwrap();
            Self { node, media }
        }

        fn state(&self, id: &str) -> Option<LinkState> {
            let links = self.node.media().links();
            links.into_iter().find(|l| &*l.who == id).map(|l| l.state)
        }

        fn say(&self) {
            let sound = OutSound {
                time_us: 0,
                level_db: -20.0,
                last: false,
                data: b"oi",
            };
            let _ = self.node.media().send_sound(SoundTrack::Voice, sound);
        }

        fn hears(&self, id: &str) -> bool {
            let sound = self.node.media().sound();
            let mut heard = false;
            while let Ok(Some(packet)) = sound.next_within(Duration::ZERO) {
                heard |= &*packet.who == id;
            }
            heard
        }
    }

    async fn wait(what: &str, done: impl Fn() -> bool) -> Duration {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < PATIENCE, "demorou demais: {what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        start.elapsed()
    }

    async fn talk(a: &Pc, b: &Pc) -> Duration {
        let (ia, ib) = (a.node.id(), b.node.id());
        a.hears(ib);
        b.hears(ia);
        let hears = |me: &Pc, id: &str, other: &Pc| {
            other.say();
            me.hears(id)
        };
        let one = wait("um ouvir", || hears(a, ib, b)).await;
        one + wait("o outro ouvir", || hears(b, ia, a)).await
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn quem_sai_volta_na_mesma_pasta_com_a_mesma_chave() {
        let lab = Lab::default();
        let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let ana = Pc::open(&lab, dirs[0].path(), "Ana").await;
        for socket in ana.node.endpoint().bound_sockets() {
            assert!(socket.ip().is_loopback(), "{socket}");
        }
        let mut before: Option<String> = None;
        for _ in 0..3 {
            let beto = Pc::open(&lab, dirs[1].path(), "Beto").await;
            println!("no laboratório se ouviram em {:?}", talk(&ana, &beto).await);
            let id = beto.node.id().to_owned();
            assert!(before.is_none_or(|before| before == id));
            let sees = |online| {
                let members = ana.node.members();
                let beto = members.into_iter().find(|m| m.id == id);
                beto.is_some_and(|m| m.name == "Beto" && m.channel.is_some() == online)
            };
            wait("a Ana ver o Beto", || sees(true)).await;
            beto.node.shutdown().await;
            wait("a Ana ver o Beto sair", || sees(false)).await;
            assert!(!ana.node.is_open_elsewhere() && !beto.node.is_open_elsewhere());
            before = Some(id);
        }
    }

    /// Copia a pasta do perfil pra outro PC, que abre com a mesma chave.
    fn copy(from: &Path, to: &Path) {
        for file in std::fs::read_dir(from).unwrap() {
            let file = file.unwrap();
            std::fs::copy(file.path(), to.join(file.file_name())).unwrap();
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "demora minutos e mostra números"]
    async fn bancada_da_mesma_identidade_aberta_em_dois_pcs() {
        for friends in 0..4 {
            let lab = Lab::default();
            let dirs: Vec<_> = (0..5).map(|_| tempfile::tempdir().unwrap()).collect();
            let first = Pc::open(&lab, dirs[0].path(), "Eu").await;
            let mut others = Vec::new();
            for dir in &dirs[2..2 + friends] {
                others.push(Pc::open(&lab, dir.path(), "Amigo").await);
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
            copy(dirs[0].path(), dirs[1].path());
            let second = Pc::open(&lab, dirs[1].path(), "Eu").await;
            let start = Instant::now();
            let mut seen = [None; 2];
            while start.elapsed() < Duration::from_secs(40) {
                for (at, pc) in [&first, &second].into_iter().enumerate() {
                    if pc.node.is_open_elsewhere() {
                        seen[at].get_or_insert(start.elapsed());
                    }
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            println!(
                "| {friends} amigos | o primeiro percebeu em {:?}, o segundo em {:?} |",
                seen[0], seen[1]
            );
        }
    }

    #[test]
    fn quem_some_sem_se_despedir_volta() {
        let runtime = || {
            let mut builder = tokio::runtime::Builder::new_multi_thread();
            builder.worker_threads(2).enable_all().build().unwrap()
        };
        let lab = Lab::default();
        let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let main = runtime();
        let ana = main.block_on(Pc::open(&lab, dirs[0].path(), "Ana"));
        for _ in 0..2 {
            let his = runtime();
            let beto = his.block_on(Pc::open(&lab, dirs[1].path(), "Beto"));
            println!(
                "depois de sumir, voltaram a se ouvir em {:?}",
                main.block_on(talk(&ana, &beto))
            );
            his.shutdown_background();
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cortar_e_religar_derruba_e_a_conversa_volta() {
        let lab = Lab::default();
        let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let mut ana = Pc::open(&lab, dirs[0].path(), "Ana").await;
        let beto = Pc::open(&lab, dirs[1].path(), "Beto").await;
        talk(&ana, &beto).await;
        lab.cut(&ana.node, &beto.node, true);
        wait("a Ana ver que parou", || {
            ana.state(beto.node.id()) == Some(LinkState::Reconnecting)
        })
        .await;
        ana.hears(beto.node.id());
        beto.say();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!ana.hears(beto.node.id()));
        // Curto: volta a mesma.
        lab.cut(&ana.node, &beto.node, false);
        talk(&ana, &beto).await;
        // Comprido: cai, e volta outra.
        lab.cut(&ana.node, &beto.node, true);
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert!(!ana.state(beto.node.id()).unwrap().is_up());
        lab.cut(&ana.node, &beto.node, false);
        println!("religado, se ouviram em {:?}", talk(&ana, &beto).await);
        let mut downs = Vec::new();
        while let Ok(event) = ana.media.try_recv() {
            if let MediaEvent::Down { why, .. } = event {
                downs.push(why);
            }
        }
        assert!(matches!(downs[..], [Down::Failed(_)]), "{downs:?}");
    }
}
