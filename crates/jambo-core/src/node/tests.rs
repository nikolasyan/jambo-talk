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
    /// As versões do app que os amigos contaram.
    releases: Arc<Mutex<Vec<u32>>>,
}

impl Pc {
    /// Um nó só na rede interna do PC (127.0.0.1).
    async fn open(name: &str, addresses: &MemoryLookup) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let profile = SavedProfile {
            name: Some(name.into()),
            avatar: None,
            banner: None,
            motion: None,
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
        let releases = Arc::<Mutex<Vec<u32>>>::default();
        let heard = releases.clone();
        // O resto ninguém lê: só esvazia o canal.
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                if let CoreEvent::Release(release) = event {
                    heard.lock().unwrap().push(release);
                }
            }
        });
        Self {
            node,
            dir,
            releases,
        }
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
        tokio::spawn(parts_loop(Arc::downgrade(&inner)));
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

#[tokio::test(flavor = "multi_thread")]
async fn quem_manda_mensagens_demais_nao_atrapalha_os_outros() {
    let ana = Pc::open("Ana", &MemoryLookup::new()).await;
    let say = |key: &SecretKey, seq, mic| {
        let presence = crate::wire::Presence {
            seq,
            channel: None,
            mic,
            cam: false,
            screen: false,
        };
        let bytes = crate::wire::seal(key, &Message::Presence(presence)).unwrap();
        ana.node.inner.on_message(&bytes, CODE);
    };
    let (pest, friend) = (SecretKey::generate(), SecretKey::generate());
    let mic = |key: &SecretKey| {
        let id = key.public().to_z32();
        let members = ana.node.members();
        members.into_iter().find(|m| m.id == id).map(|m| m.mic)
    };
    let start = Instant::now();
    let heard = (1..=2_000)
        .filter(|n| {
            let on = n % 2 == 0;
            say(&pest, *n, on);
            mic(&pest) == Some(on)
        })
        .count();
    // Metade das ignoradas coincide com o que já se via. As outras contam a folga e o que voltou
    // dela enquanto o teste rodava, que depende do PC.
    let most = 1_100 + 20 * (start.elapsed().as_secs() as usize + 1);
    assert!(heard < most, "ouviu {heard} de 2000, e o máximo era {most}");
    say(&friend, 1, true);
    assert_eq!(mic(&friend), Some(true));
    // Parou um pouco: volta a valer.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = mic(&pest).unwrap();
    say(&pest, 2_001, !before);
    assert_eq!(mic(&pest), Some(!before));
}

fn photo(width: u16) -> Option<String> {
    use crate::photo::fake;
    let image = fake::base64(&fake::jpeg(width, 100));
    Some(format!("data:image/jpeg;base64,{image}"))
}

/// Quantos perfis este PC já mandou.
fn profiles_sent(pc: &Pc) -> usize {
    pc.node.inner.profiles_sent.load(Ordering::Relaxed)
}

#[tokio::test(flavor = "multi_thread")]
async fn o_perfil_so_vai_quando_muda_ou_pra_quem_nao_tem() {
    let (ana, beto) = connected_pair().await;
    let shown = |width| ana.sees(&beto).is_some_and(|b| b.avatar == photo(width));
    let save = |width| beto.node.save_profile("Beto".into(), photo(width));
    save(9).await.unwrap();
    wait("a foto chegar", PATIENCE, || shown(9)).await;
    // Todos sabem pedir, e todos já têm.
    for pc in [&ana, &beto] {
        wait("saberem que o outro pede", PATIENCE, || {
            !pc.node.inner.someone_cannot_ask()
        })
        .await;
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    let before = profiles_sent(&beto);
    // Um vizinho que volta não faz a foto sair de novo.
    let id = ana.node.inner.endpoint.id();
    beto.node.inner.greet([id].iter()).await;
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert_eq!(profiles_sent(&beto), before);

    // A Ana perdeu a mensagem com a foto nova: ela mesma pede.
    let inner = &beto.node.inner;
    inner.local.lock().unwrap().profile.avatar = photo(8);
    inner.announce(false).await;
    wait("a Ana pedir a foto", PATIENCE, || shown(8)).await;
    assert_eq!(profiles_sent(&beto), before + 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_versao_publicada_chega_nos_amigos_uma_vez_so() {
    let (ana, beto) = connected_pair().await;
    let heard = |pc: &Pc| pc.releases.lock().unwrap().clone();
    assert!(heard(&ana).is_empty(), "sem saber de nenhuma, não conta");
    let start = Instant::now();
    beto.node.tell_release(2_003).await;
    wait("a Ana saber", PATIENCE, || heard(&ana) == [2_003]).await;
    assert!(start.elapsed() < Duration::from_secs(2), "na hora");
    // Os anúncios seguintes repetem o número, e a Ana não ouve de novo.
    for _ in 0..3 {
        beto.node.inner.announce(false).await;
    }
    beto.node.tell_release(2_004).await;
    wait("a Ana saber da outra", PATIENCE, || {
        heard(&ana) == [2_003, 2_004]
    })
    .await;
    assert!(heard(&beto).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn pra_um_app_antigo_o_perfil_continua_indo_sozinho() {
    let (ana, beto) = connected_pair().await;
    wait("a Ana saber que o Beto pede", PATIENCE, || {
        !ana.node.inner.someone_cannot_ask()
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let before = profiles_sent(&ana);
    // Alguém da 0.2.2: anuncia o que sabe fazer, sem a marca do perfil.
    let old = SecretKey::generate();
    let presence = Message::Presence(crate::wire::Presence {
        seq: 1,
        channel: None,
        mic: true,
        cam: false,
        screen: false,
    });
    let abilities = Message::Abilities(crate::wire::Abilities {
        seq: 2,
        items: vec![(crate::wire::ABILITY_MEDIA, 1)],
    });
    for message in [presence, abilities] {
        let bytes = crate::wire::seal(&old, &message).unwrap();
        ana.node.inner.on_message(&bytes, CODE);
    }
    assert!(ana.node.inner.someone_cannot_ask());
    ana.node.inner.greet([old.public()].iter()).await;
    wait("o perfil ir sozinho", PATIENCE, || {
        profiles_sent(&ana) == before + 1
    })
    .await;
    drop(beto);
}

#[tokio::test(flavor = "multi_thread")]
async fn banner_chega_nos_amigos_fica_no_disco_e_some_quando_tirado() {
    use crate::photo::fake;
    let (ana, beto) = connected_pair().await;
    let banner = |width| {
        let image = fake::base64(&fake::jpeg(width, 200));
        format!("data:image/jpeg;base64,{image}")
    };
    let save =
        |image: Option<String>| (beto.node).save_whole_profile("Beto".into(), None, image, None);
    let shown = || ana.sees(&beto).and_then(|b| b.banner);
    // Pôr um e trocar logo em seguida: os dois chegam.
    for width in [600, 599] {
        save(Some(banner(width))).await.unwrap();
        wait("a Ana ver o banner", PATIENCE, || {
            shown() == Some(banner(width))
        })
        .await;
    }
    // Aparece antes de ir pro disco.
    let known = || ana.node.inner.store.load_members()[beto.node.id()].clone();
    wait("ir pro disco", PATIENCE, || {
        known().banner == Some(banner(599))
    })
    .await;
    assert_eq!(beto.saved().0.banner, Some(banner(599)));

    // Trocar só o nome não mexe nele.
    beto.node.save_profile("Betão".into(), None).await.unwrap();
    assert_eq!(beto.node.profile().banner, Some(banner(599)));

    save(None).await.unwrap();
    wait("o banner sumir", PATIENCE, || shown().is_none()).await;
    let heavy = format!("{}{}", banner(600), "A".repeat(config::MAX_BANNER_BYTES));
    for bad in [heavy, "javascript:1".into()] {
        assert!(save(Some(bad)).await.is_err());
    }
}

/// Uma animação de vários pedaços.
fn motion(seed: u8) -> Blob {
    let mut image = crate::photo::fake::jpeg(100, 100);
    image.extend((0..4_000).map(|n| (n / 9) as u8 ^ seed));
    crate::motion::pack(&[(50, image.clone()), (50, image)]).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_foto_que_se_mexe_chega_e_some_quando_a_foto_troca() {
    use crate::photo::fake;
    let (ana, beto) = connected_pair().await;
    let photo = |width| {
        let image = fake::base64(&fake::jpeg(width, 100));
        Some(format!("data:image/jpeg;base64,{image}"))
    };
    let save = |motion| (beto.node).save_whole_profile("Beto".into(), photo(9), None, motion);
    let shown = || ana.sees(&beto).and_then(|b| b.motion);
    save(Some(motion(1))).await.unwrap();
    wait("a Ana ver a animação", PATIENCE, || {
        shown() == Some(motion(1))
    })
    .await;
    assert_eq!(beto.saved().0.motion, Some(motion(1)));
    let known = || ana.node.inner.store.load_members()[beto.node.id()].clone();
    wait("ir pro disco", PATIENCE, || {
        known().motion == Some(motion(1))
    })
    .await;

    // Trocar só o nome não mexe nela; trocar a foto tira.
    let name = || "Betão".to_owned();
    beto.node.save_profile(name(), photo(9)).await.unwrap();
    assert!(beto.node.profile().motion.is_some());
    beto.node.save_profile(name(), photo(8)).await.unwrap();
    assert!(beto.node.profile().motion.is_none());
    wait("a animação sumir", PATIENCE, || shown().is_none()).await;
    assert!(save(Some(b"lixo".to_vec().into())).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn os_sons_do_grupo_sao_de_todos_e_ficam_no_disco() {
    let (ana, beto) = connected_pair().await;
    let sound = |seed: u8| crate::sounds::pack([[seed; 900].as_slice(); 8]).unwrap();
    let data = |pc: &Pc, which| {
        let view = pc.node.sounds();
        let pick = match which {
            Which::Enter => view.enter,
            Which::Leave => view.leave,
        };
        pick.and_then(|pick| pick.data)
    };
    ana.node
        .set_group_sound(Which::Enter, Some(sound(1)))
        .await
        .unwrap();
    (beto.node)
        .set_group_sound(Which::Leave, Some(sound(2)))
        .await
        .unwrap();
    for pc in [&ana, &beto] {
        wait("os dois sons chegarem", PATIENCE, || {
            data(pc, Which::Enter) == Some(sound(1)) && data(pc, Which::Leave) == Some(sound(2))
        })
        .await;
    }
    assert_eq!(beto.node.sounds().enter.unwrap().by, ana.node.id());

    // Reabrindo o app, continuam lá. Em outro grupo, não; e na volta, sim.
    let saved = |pc: &Pc| Inner::saved_sounds(&Store::new(pc.dir.path()), Some(CODE)).view();
    // Vale na hora, antes de ir pro disco.
    wait("os sons irem pro disco", PATIENCE, || {
        saved(&beto) == beto.node.sounds()
    })
    .await;
    let other = "codigo-do-outro-grupo".to_owned();
    beto.node.set_group_code(other.clone()).await.unwrap();
    assert_eq!(beto.node.sounds(), SoundsView::default());
    beto.node.set_group_code(CODE.into()).await.unwrap();
    assert_eq!(data(&beto, Which::Enter), Some(sound(1)));
    beto.node.set_group_code(other).await.unwrap();
    beto.node.forget_group(CODE.into()).await.unwrap();
    assert_eq!(saved(&beto), SoundsView::default());

    // Voltar pro padrão e som que não presta.
    ana.node.set_group_sound(Which::Enter, None).await.unwrap();
    assert!(ana.node.sounds().enter.is_none());
    let bad = Some(b"lixo".to_vec().into());
    assert!(ana.node.set_group_sound(Which::Enter, bad).await.is_err());
}

/// Quanto pesa um perfil no tamanho máximo, com os sons do grupo, num grupo de seis:
/// `cargo test -p jambo-core --release -- --ignored --nocapture quanto_pesa`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "é uma medida, leva quase um minuto"]
async fn quanto_pesa_um_perfil_cheio_num_grupo_de_seis() {
    use crate::photo::fake;
    let addresses = MemoryLookup::new();
    let mut pcs = Vec::new();
    for name in ["Ana", "Beto", "Caio", "Duda", "Eva", "Fábio"] {
        let pc = Pc::open(name, &addresses).await;
        let friends: Vec<&Pc> = pcs.iter().collect();
        pc.join(&friends).await;
        pcs.push(pc);
    }
    let ana = &pcs[0];
    wait("todos se verem", PATIENCE * 3, || {
        let online = |pc: &Pc| pc.node.members().iter().filter(|m| m.online).count();
        pcs.iter().all(|pc| online(pc) == 6)
    })
    .await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let sent = |pc: &Pc| pc.node.inner.endpoint.metrics().socket.send_ipv4.get();
    // O que cada um manda por segundo, segundo a segundo, até `done`.
    let watch = async |done: &dyn Fn(u32) -> bool| {
        let mut before: Vec<u64> = pcs.iter().map(sent).collect();
        let mut rates: Vec<Vec<u64>> = Vec::new();
        while !done(rates.len() as u32) {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let now: Vec<u64> = pcs.iter().map(sent).collect();
            let step = now.iter().zip(&before).map(|(n, b)| (n - b) * 8 / 1000);
            rates.push(step.collect());
            before = now;
        }
        rates
    };
    let tell = |what: &str, rates: &[Vec<u64>]| {
        let of = |i: usize| rates.iter().map(move |r| r[i]);
        for i in 0..pcs.len() {
            let (all, max) = (of(i).sum::<u64>(), of(i).max().unwrap_or(0));
            let mean = all / rates.len() as u64;
            println!("{what}: PC {i} manda {mean} kbps em média, {max} no pior segundo");
        }
    };
    tell("parado", &watch(&|n| n == 10).await);

    let mut image = fake::jpeg(100, 100);
    image.extend((0..47_000_u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8));
    let motion = crate::motion::pack(&[(50, image.clone()), (50, image.clone())]).unwrap();
    image.truncate(config::MAX_BANNER_BYTES * 3 / 4 - 100);
    let url = |image: &[u8]| Some(format!("data:image/jpeg;base64,{}", fake::base64(image)));
    let (photo, banner) = (url(&fake::jpeg(100, 100)), url(&image));
    let sound = |seed: u8| crate::sounds::pack([[seed; 160].as_slice(); 150]).unwrap();
    let size = motion.len() + image.len() + sound(1).len() * 2;
    let start = Instant::now();
    let name = "Ana".to_owned();
    let saved = ana
        .node
        .save_whole_profile(name, photo, banner, Some(motion));
    saved.await.unwrap();
    for (which, seed) in [(Which::Enter, 1), (Which::Leave, 2)] {
        let set = ana.node.set_group_sound(which, Some(sound(seed)));
        set.await.unwrap();
    }
    let has_all = |pc: &Pc| {
        let sounds = pc.node.sounds();
        let has = |pick: Option<crate::sounds::SoundPick>| pick.is_some_and(|p| p.data.is_some());
        let ana = pc.sees(ana).unwrap();
        ana.banner.is_some() && ana.motion.is_some() && has(sounds.enter) && has(sounds.leave)
    };
    let rates = watch(&|n| n >= 120 || pcs[1..].iter().all(has_all)).await;
    assert!(pcs[1..].iter().all(has_all), "não chegou em 120 s");
    tell("mandando", &rates);
    println!("{size} bytes pros 5 amigos em {:.0?}", start.elapsed());
    let total: u64 = rates.iter().map(|r| r[0]).sum::<u64>() / 8;
    println!("a Ana mandou {total} KB no total");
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
