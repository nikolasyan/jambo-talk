//! Dois nós de verdade conversando dentro deste PC, sem internet: o gossip é
//! o mesmo do app, só a busca pela DHT fica de fora.

use std::time::{Duration, Instant};

use distributed_topic_tracker::{GossipReceiver, GossipSender};
use iroh::{
    address_lookup::memory::MemoryLookup, endpoint::presets, Endpoint, EndpointAddr, RelayMode,
    SecretKey,
};
use iroh_gossip::TopicId;
use tempfile::TempDir;

use super::{inner::now_ms, loops::receive_loop, *};
use crate::channels::{Stamp, GENERAL_ID};

const CODE: &str = "codigo-dos-testes";

struct Pc {
    node: Node,
    // A pasta some quando o teste acaba.
    dir: TempDir,
}

impl Pc {
    /// Um nó só na rede interna do PC (127.0.0.1).
    async fn open(name: &str, addresses: &MemoryLookup) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let profile = SavedProfile {
            name: Some(name.into()),
            avatar: None,
            group_code: Some(CODE.into()),
        };
        let store = Store::new(dir.path());
        store.turn().save_profile(&profile).unwrap();
        Self::open_in(dir, addresses).await
    }

    /// O mesmo, com o que já estiver na pasta.
    async fn open_in(dir: TempDir, addresses: &MemoryLookup) -> Self {
        let key = SecretKey::generate();
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .address_lookup(addresses.clone())
            .transport_config(crate::media::transport_config())
            .secret_key(key.clone())
            .bind()
            .await
            .unwrap();
        addresses.add_endpoint_info(
            EndpointAddr::new(endpoint.id()).with_ip_addr(endpoint.bound_sockets()[0]),
        );
        let store = Store::new(dir.path());
        let profile = store.load_profile().unwrap();
        let code = profile.group_code.clone();
        let (node, mut events) =
            Node::open(store, profile, code, key, endpoint, Timing::default(), None);
        // Ninguém lê os eventos aqui: só esvazia o canal.
        tokio::spawn(async move { while events.recv().await.is_some() {} });
        Self { node, dir }
    }

    /// Lê do disco como se o app abrisse de novo.
    fn saved(&self) -> (SavedProfile, GroupState) {
        let store = Store::new(self.dir.path());
        let group = store.load_group().unwrap();
        (store.load_profile().unwrap(), group)
    }

    fn channels(&self) -> Vec<String> {
        let channels = self.node.group().channels;
        channels.into_iter().map(|c| c.name).collect()
    }

    /// Entra no grupo e liga os mesmos laços do app que não dependem da
    /// internet.
    async fn join(&self, friends: &[&Pc]) {
        let inner = self.node.inner.clone();
        let friends = friends.iter().map(|f| f.node.inner.endpoint.id()).collect();
        let topic = inner
            .gossip
            .subscribe(TopicId::from_bytes([1; 32]), friends)
            .await
            .unwrap();
        let (sender, receiver) = topic.split();
        let sender = GossipSender::new(sender, Default::default());
        let receiver = GossipReceiver::new(receiver, Default::default());
        *inner.sender.lock().unwrap() = Some(sender);
        tokio::spawn(heartbeat_loop(inner.clone()));
        tokio::spawn(async move {
            receive_loop(&inner, receiver, CODE).await;
            *inner.sender.lock().unwrap() = None;
        });
    }

    /// Como este PC vê o outro.
    fn sees(&self, other: &Pc) -> Option<MemberView> {
        let id = other.node.id();
        self.node.members().into_iter().find(|m| m.id == id)
    }

    fn sees_in_channel(&self, other: &Pc) -> bool {
        self.sees(other).is_some_and(|m| m.channel.is_some())
    }
}

async fn wait(what: &str, limit: Duration, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < limit, "demorou demais: {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

const PATIENCE: Duration = Duration::from_secs(10);

async fn connected_pair() -> (Pc, Pc) {
    let addresses = MemoryLookup::new();
    let ana = Pc::open("Ana", &addresses).await;
    let beto = Pc::open("Beto", &addresses).await;
    ana.join(&[]).await;
    beto.join(&[&ana]).await;
    beto.node.join_channel(GENERAL_ID.into()).await.unwrap();
    beto.node.set_media(true, true, true).await;
    wait("a Ana ver o Beto no canal", PATIENCE, || {
        ana.sees(&beto)
            .is_some_and(|b| b.name == "Beto" && b.channel.is_some() && b.screen)
    })
    .await;
    (ana, beto)
}

#[tokio::test(flavor = "multi_thread")]
async fn fechar_o_app_tira_a_pessoa_do_canal_na_hora() {
    let (ana, beto) = connected_pair().await;
    let start = Instant::now();
    // Enquanto fecha, o resto do app ainda tenta pôr o Beto de volta.
    let insist = async {
        for _ in 0..30 {
            let _ = beto.node.join_channel(GENERAL_ID.into()).await;
            beto.node.set_media(true, true, true).await;
            // E as mensagens que chegam fazem o laço de escuta largar o grupo
            // antes de a despedida sair.
            ana.node.set_media(true, false, false).await;
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::join!(beto.node.shutdown(), insist);
    let took = start.elapsed();
    let limit = Duration::from_millis(config::GOODBYE_MS + config::CLOSE_MS + 500);
    assert!(took < limit, "fechar levou {took:?}");

    // Bem antes dos 15 s do prazo de offline.
    wait("a Ana ver o Beto sair", Duration::from_secs(1), || {
        !ana.sees_in_channel(&beto)
    })
    .await;
    let seen = ana.sees(&beto).unwrap();
    assert!(!seen.cam && !seen.screen);
    // E ele não volta sozinho.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!ana.sees_in_channel(&beto));

    // Fechar de novo não trava nem espera.
    let start = Instant::now();
    beto.node.shutdown().await;
    assert!(start.elapsed() < Duration::from_millis(100));
}

#[tokio::test(flavor = "multi_thread")]
async fn fechar_sem_ninguem_conectado_nao_espera() {
    let ana = Pc::open("Ana", &MemoryLookup::new()).await;
    ana.join(&[]).await;
    let start = Instant::now();
    ana.node.shutdown().await;
    let took = start.elapsed();
    assert!(took < Duration::from_millis(config::CLOSE_MS), "{took:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn canais_atravessam_a_rede_e_ficam_no_disco() {
    let (ana, beto) = connected_pair().await;
    let id = ana.node.create_channel("Jogatina".into()).await.unwrap();
    wait("o Beto receber o canal", PATIENCE, || {
        beto.node.group().channels.iter().any(|c| c.id == id)
    })
    .await;
    beto.node
        .rename_channel(id.clone(), "Joguinhos".into())
        .await
        .unwrap();
    wait("a Ana receber o nome novo", PATIENCE, || {
        ana.node
            .group()
            .channels
            .iter()
            .any(|c| c.name == "Joguinhos")
    })
    .await;
    ana.node.delete_channel(id).await.unwrap();
    wait("o canal sumir do Beto", PATIENCE, || {
        beto.node.group().channels.len() == 1
    })
    .await;
    wait("os dois gravarem o mesmo", PATIENCE, || {
        ana.saved().1 == beto.saved().1
    })
    .await;
    let known = ana.node.inner.store.load_members();
    assert_eq!(known[beto.node.id()].name, "Beto");
}

#[tokio::test(flavor = "multi_thread")]
async fn perfil_e_sinalizacao_fora_do_limite_sao_recusados_aqui() {
    let ana = Pc::open("Ana", &MemoryLookup::new()).await;
    let comprido = "a".repeat(crate::names::MAX_NAME_CHARS + 1);
    assert!(ana.node.save_profile(comprido, None).await.is_err());
    assert_eq!(ana.node.profile().name.as_deref(), Some("Ana"));
    let to = SecretKey::generate().public().to_z32();
    let payload = "x".repeat(config::MAX_SIGNAL_BYTES + 1);
    assert!(ana.node.send_signal(&to, payload).await.is_err());
}

/// Põe uma pasta no lugar do arquivo: ele existe, mas não abre nem grava.
fn block(pc: &TempDir, file: &str) {
    let _ = std::fs::remove_file(pc.path().join(file));
    std::fs::create_dir(pc.path().join(file)).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn canais_e_membros_que_nao_abrem_nao_impedem_o_app_de_abrir() {
    let dir = tempfile::tempdir().unwrap();
    block(&dir, "members.json");
    block(&dir, "group.json");
    let ana = Pc::open_in(dir, &MemoryLookup::new()).await;
    assert_eq!(ana.channels(), ["Geral"]);
    // Criar vale, mas não grava por cima do que não conseguiu ler.
    ana.node.create_channel("Novo".into()).await.unwrap();
    assert_eq!(ana.channels(), ["Geral", "Novo"]);

    // O arquivo voltou a abrir: os canais dele se juntam com os de agora.
    let mut old = GroupState::default();
    old.create("Antigo", Stamp::new(1_000, "ana")).unwrap();
    let path = ana.dir.path().join("group.json");
    std::fs::remove_dir(&path).unwrap();
    std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
    tokio::spawn(heartbeat_loop(ana.node.inner.clone()));
    wait("os canais voltarem", PATIENCE, || {
        ana.channels() == ["Geral", "Antigo", "Novo"]
    })
    .await;
    wait("os canais irem pro disco", PATIENCE, || {
        ana.saved().1.views().len() == 3
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn trocar_de_grupo_acontece_inteiro_ou_nao_acontece() {
    let other = "codigo-do-outro-grupo";
    for file in ["group.json", "groups.json", "members.json", "profile.json"] {
        let ana = Pc::open("Ana", &MemoryLookup::new()).await;
        ana.node.create_channel("Antigo".into()).await.unwrap();
        ana.node.join_channel(GENERAL_ID.into()).await.unwrap();
        let path = ana.dir.path().join(file);
        let before = std::fs::read(&path).unwrap_or_default();
        let (_, group) = ana.saved();
        block(&ana.dir, file);

        // Falhou, e falha igual da segunda vez: nada de "já é esse código".
        for _ in 0..2 {
            let result = ana.node.set_group_code(other.into()).await;
            assert!(result.is_err(), "{file}");
            assert_eq!(ana.node.profile().group_code.as_deref(), Some(CODE));
            assert_eq!(ana.channels(), ["Geral", "Antigo"], "{file}");
            assert!(ana.node.members()[0].channel.is_some());
        }
        std::fs::remove_dir(&path).unwrap();
        if !before.is_empty() {
            std::fs::write(&path, before).unwrap();
        }
        let (profile, saved) = ana.saved();
        assert_eq!(profile.group_code.as_deref(), Some(CODE));
        assert_eq!(saved, group, "{file}: o disco não voltou como estava");

        // Destravou: agora troca tudo.
        ana.node.set_group_code(other.into()).await.unwrap();
        assert_eq!(ana.channels(), ["Geral"]);
        assert!(ana.node.members()[0].channel.is_none());
        let (profile, saved) = ana.saved();
        assert_eq!(profile.group_code.as_deref(), Some(other));
        assert_eq!(saved, GroupState::default());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn voltar_pra_um_grupo_guardado_traz_os_canais_dele() {
    let other = "codigo-do-outro-grupo";
    let ana = Pc::open("Ana", &MemoryLookup::new()).await;
    ana.node.create_channel("Jogos".into()).await.unwrap();
    assert!(ana.node.profile().groups.is_empty());

    ana.node.set_group_code(other.into()).await.unwrap();
    ana.node.create_channel("Trabalho".into()).await.unwrap();
    assert_eq!(ana.channels(), ["Geral", "Trabalho"]);
    let groups = ana.node.profile().groups;
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].code, CODE);
    assert_eq!(groups[0].channels, ["Geral", "Jogos"]);
    assert_eq!(ana.node.profile().codes(), [other, CODE]);

    let back = ana.node.set_group_code(CODE.into()).await.unwrap();
    assert_eq!(ana.channels(), ["Geral", "Jogos"]);
    assert_eq!(ana.saved().1.views().len(), 2);
    assert_eq!(back.groups.len(), 1, "o de agora não aparece na lista");
    assert_eq!(back.groups[0].channels, ["Geral", "Trabalho"]);

    // Fechou no meio da troca, com os canais ainda vazios: voltam da lista.
    let store = Store::new(ana.dir.path());
    store.turn().save_group(&GroupState::default()).unwrap();
    drop(store);
    let ana = Pc::open_in(ana.dir, &MemoryLookup::new()).await;
    assert_eq!(ana.channels(), ["Geral", "Jogos"]);

    let left = ana.node.forget_group(other.into()).await.unwrap();
    assert!(left.groups.is_empty());
    let disk = std::fs::read_to_string(ana.dir.path().join("groups.json")).unwrap();
    assert!(!disk.contains(other), "o código apagado ficou no disco");
    assert_eq!(ana.channels(), ["Geral", "Jogos"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn mensagem_atrasada_do_grupo_antigo_e_ignorada() {
    let ana = Pc::open("Ana", &MemoryLookup::new()).await;
    let mut old = GroupState::default();
    old.create("Do antigo", Stamp::new(1_000, "x")).unwrap();
    let presence = crate::wire::Presence {
        seq: 1,
        channel: None,
        mic: true,
        cam: false,
        screen: false,
    };
    ana.node
        .set_group_code("codigo-do-outro-grupo".into())
        .await
        .unwrap();
    for message in [Message::Group(old), Message::Presence(presence)] {
        let bytes = crate::wire::seal(&SecretKey::generate(), &message).unwrap();
        ana.node.inner.on_message(&bytes, CODE);
    }
    assert_eq!(ana.channels(), ["Geral"]);
    assert_eq!(ana.node.members().len(), 1);
}

/// Um antivírus segurando o arquivo atrasa a gravação, mas não o app.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn arquivo_preso_nao_trava_o_estado_nem_perde_a_gravacao() {
    use crate::files::{hold, SHARE_READ_WRITE};

    let ana = Pc::open("Ana", &MemoryLookup::new()).await;
    ana.node.create_channel("Um".into()).await.unwrap();
    let path = ana.dir.path().join("group.json");
    let release = hold(&path, SHARE_READ_WRITE, Duration::from_millis(400));
    let saving = tokio::spawn({
        let node = ana.node.clone();
        async move { node.create_channel("Dois".into()).await }
    });
    wait("o canal aparecer", Duration::from_millis(200), || {
        ana.channels().len() == 3
    })
    .await;
    assert!(!saving.is_finished(), "o arquivo nem chegou a ficar preso");
    let start = Instant::now();
    let _ = (ana.node.group(), ana.node.members());
    assert!(start.elapsed() < Duration::from_millis(50));
    saving.await.unwrap().unwrap();
    release.join().unwrap();
    assert_eq!(ana.saved().1.views().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn disco_falhando_nao_vira_erro_do_que_ja_foi_anunciado() {
    let (ana, beto) = connected_pair().await;
    block(&ana.dir, "group.json");
    ana.node.create_channel("Jogatina".into()).await.unwrap();
    wait("o Beto receber o canal", PATIENCE, || {
        beto.channels() == ["Geral", "Jogatina"]
    })
    .await;
    // O disco voltou a funcionar só na hora de fechar: ainda dá tempo.
    std::fs::remove_dir(ana.dir.path().join("group.json")).unwrap();
    ana.node.shutdown().await;
    assert_eq!(ana.saved().1.views().len(), 2);

    // E com ele falhando até o fim, fechar não passa do teto.
    block(&beto.dir, "group.json");
    beto.node.rename_group("Outro".into()).await.unwrap();
    let start = Instant::now();
    beto.node.shutdown().await;
    let limit = Duration::from_millis(config::GOODBYE_MS + config::CLOSE_MS + 500);
    assert!(start.elapsed() < limit, "{:?}", start.elapsed());
}

/// Um PC cujo `group.json` tem um canal criado `ahead_ms` depois da hora
/// daqui: ou este PC já esteve adiantado, ou está atrasado agora.
async fn with_channel_ahead(ahead_ms: u64) -> (Pc, String, u64) {
    let dir = tempfile::tempdir().unwrap();
    let mut group = GroupState::default();
    let at_ms = now_ms() + ahead_ms;
    let id = group.create("Jogatina", Stamp::new(at_ms, "ana")).unwrap();
    Store::new(dir.path()).turn().save_group(&group).unwrap();
    let pc = Pc::open_in(dir, &MemoryLookup::new()).await;
    (pc, id, at_ms)
}

const HOUR_MS: u64 = 60 * 60 * 1000;

/// A presença de um amigo cujo relógio marca `at_ms`.
fn hear_friend(pc: &Pc, at_ms: u64) {
    *pc.node.inner.group_code.lock().unwrap() = Some(CODE.into());
    let presence = Message::Presence(crate::wire::Presence {
        seq: at_ms * 1000,
        channel: None,
        mic: true,
        cam: false,
        screen: false,
    });
    let bytes = crate::wire::seal(&SecretKey::generate(), &presence).unwrap();
    pc.node.inner.on_message(&bytes, CODE);
}

#[tokio::test(flavor = "multi_thread")]
async fn relogio_atrasado_nao_rebaixa_as_mudancas_de_ninguem() {
    let (beto, id, created) = with_channel_ahead(3 * HOUR_MS).await;
    let stamp = || {
        beto.node.inner.group.lock().unwrap().channels[&id]
            .deleted
            .stamp
            .at_ms
    };
    // Nem antes do teste da hora, nem com ele dizendo que está atrasado, nem
    // com os amigos três horas na frente.
    hear_friend(&beto, now_ms() + 3 * HOUR_MS);
    assert_eq!(stamp(), created);
    beto.node.inner.clock_checked(-3 * 60 * 60);
    hear_friend(&beto, now_ms());
    assert_eq!(stamp(), created);
    // Apagar tem que ser mais novo que criar, senão a 0.1.1 nunca vê.
    beto.node.delete_channel(id.clone()).await.unwrap();
    assert!(stamp() > created);
    assert_eq!(beto.channels(), ["Geral"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn acertar_o_relogio_adiantado_traz_as_mudancas_pro_presente() {
    // Com a resposta dos servidores de hora e, sem ela, com a hora de um amigo.
    for sntp in [true, false] {
        let (beto, id, ahead) = with_channel_ahead(24 * HOUR_MS).await;
        if sntp {
            beto.node.inner.clock_checked(0);
        } else {
            hear_friend(&beto, now_ms());
        }
        let (_, saved) = beto.saved();
        for group in [saved, beto.node.inner.group.lock().unwrap().clone()] {
            let channel = &group.channels[&id];
            for at_ms in [
                channel.name.stamp.at_ms,
                channel.deleted.stamp.at_ms,
                channel.created_ms,
            ] {
                assert!(at_ms < ahead && at_ms <= now_ms(), "sntp: {sntp}");
            }
        }
    }
}

mod with_media {
    //! A mídia seguindo a presença de verdade, com o gossip junto.

    use super::*;
    use crate::media::{Down, LinkState, MediaEvent, OutSound, SoundTrack, Track};

    type Events = mpsc::UnboundedReceiver<MediaEvent>;

    fn up(me: &Pc, other: &Pc) -> bool {
        let links = me.node.media().links();
        links
            .iter()
            .any(|l| *l.who == *other.node.id() && l.state == LinkState::Direct)
    }

    async fn heard(from: &Pc, to: &Pc) {
        let sound = to.node.media().sound();
        wait("a voz chegar", PATIENCE, || {
            let voice = from.node.media();
            let packet = OutSound {
                time_us: 0,
                level_db: -20.0,
                last: false,
                data: b"oi",
            };
            voice.send_sound(SoundTrack::Voice, packet).unwrap();
            std::iter::from_fn(|| sound.try_next().unwrap()).any(|p| *p.who == *from.node.id())
        })
        .await;
    }

    /// Ligados na mídia e no mesmo grupo, ainda fora de qualquer canal.
    async fn people<const N: usize>() -> ([Pc; N], [Events; N]) {
        let addresses = MemoryLookup::new();
        let mut pcs = Vec::new();
        for n in 0..N {
            pcs.push(Pc::open(&format!("Pessoa {n}"), &addresses).await);
        }
        let events = pcs
            .iter()
            .map(|pc| pc.node.media().enable())
            .collect::<Vec<_>>();
        for (n, pc) in pcs.iter().enumerate() {
            pc.join(&pcs[..n].iter().collect::<Vec<_>>()).await;
            pc.node.media().start(Track::Sound(SoundTrack::Voice));
        }
        let (Ok(pcs), Ok(events)) = (pcs.try_into(), events.try_into()) else {
            unreachable!()
        };
        (pcs, events)
    }

    fn downs(events: &mut Events) -> Vec<Down> {
        std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|e| match e {
                MediaEvent::Down { why, .. } => Some(why),
                _ => None,
            })
            .collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn entrar_e_sair_rapido_do_canal_termina_certo() {
        let ([ana, beto, caio], _events) = people::<3>().await;
        let channel = ana.node.create_channel("Jogatina".into()).await.unwrap();
        wait("o canal chegar", PATIENCE, || {
            [&beto, &caio].iter().all(|pc| pc.channels().len() == 2)
        })
        .await;
        for _ in 0..10 {
            for pc in [&ana, &beto, &caio] {
                pc.node.join_channel(GENERAL_ID.into()).await.unwrap();
                pc.node.join_channel(channel.clone()).await.unwrap();
                pc.node.leave_channel().await;
            }
        }
        ana.node.join_channel(GENERAL_ID.into()).await.unwrap();
        beto.node.join_channel(GENERAL_ID.into()).await.unwrap();
        caio.node.join_channel(channel).await.unwrap();
        wait("a Ana e o Beto conectarem", PATIENCE, || {
            up(&ana, &beto) && up(&beto, &ana)
        })
        .await;
        heard(&ana, &beto).await;
        heard(&beto, &ana).await;
        wait("o Caio ficar sozinho", PATIENCE, || {
            caio.node.media().links().is_empty()
                && [&ana, &beto]
                    .iter()
                    .all(|pc| pc.node.media().links().len() == 1)
        })
        .await;
        for (a, b) in [(&ana, &beto), (&beto, &caio)] {
            wait("saber a versão do outro", PATIENCE, || {
                a.node.media().needs_update(b.node.id()) == Some(false)
            })
            .await;
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn sair_do_canal_do_grupo_ou_do_app_corta_na_hora() {
        for leave in ["canal", "grupo", "app"] {
            let ([ana, beto], [_, mut events]) = people::<2>().await;
            for pc in [&ana, &beto] {
                pc.node.join_channel(GENERAL_ID.into()).await.unwrap();
            }
            wait("conectarem", PATIENCE, || {
                up(&ana, &beto) && up(&beto, &ana)
            })
            .await;
            assert_eq!(downs(&mut events), []);
            let start = Instant::now();
            let leaving = {
                let node = ana.node.clone();
                tokio::spawn(async move {
                    match leave {
                        "canal" => node.leave_channel().await,
                        "grupo" => {
                            let other = "codigo-do-outro-grupo".to_owned();
                            node.set_group_code(other).await.unwrap();
                        }
                        _ => node.shutdown().await,
                    }
                })
            };
            wait("o Beto notar", Duration::from_secs(2), || !up(&beto, &ana)).await;
            let took = start.elapsed();
            // A troca de grupo só vale depois de gravada, e o disco pode estar ocupado.
            let most = if leave == "grupo" { 1_500 } else { 300 };
            assert!(took < Duration::from_millis(most), "{leave}: {took:?}");
            leaving.await.unwrap();
            assert!(ana.node.media().links().is_empty());
            assert_eq!(downs(&mut events), [Down::Left], "{leave}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn sem_ligar_a_midia_nada_muda_pros_outros() {
        let (ana, beto) = connected_pair().await;
        ana.node.join_channel(GENERAL_ID.into()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(ana.node.media().links().is_empty());
        // Quem ligou vê quem não ligou como antigo.
        let _events = ana.node.media().enable();
        wait("a Ana notar", PATIENCE, || {
            let links = ana.node.media().links();
            links.first().map(|l| l.state) == Some(LinkState::NeedsUpdate)
        })
        .await;
        assert_eq!(ana.node.media().needs_update(beto.node.id()), Some(true));
    }
}
