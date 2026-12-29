//! Nós de verdade conversando dentro deste PC, sem internet. A presença é ditada pelo teste:
//! aqui o que se prova é a mídia. Com o gossip junto, os testes estão em `node::tests`.

use std::{
    collections::HashMap,
    future::Future,
    net::SocketAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

use iroh::{
    address_lookup::memory::MemoryLookup, endpoint::presets, protocol::Router, Endpoint,
    EndpointAddr, RelayMode, SecretKey,
};

use super::{
    control::{self, Control, Hello},
    relay_sim::{Limits, Relay},
    sim::{Net, Road},
    *,
};
use crate::views::MemberView;

mod critic;
mod side;

const V4: &str = "127.0.0.1:0";
const V6: &str = "[::1]:0";
const PATIENCE: Duration = Duration::from_secs(15);

/// Tempos curtos, pra os testes não demorarem.
fn quick() -> Timing {
    Timing {
        other_first: Duration::from_millis(600),
        presence: Duration::from_secs(2),
        quiet: Duration::from_millis(1_200),
        dead: Duration::from_millis(2_500),
        hold: Duration::from_millis(1_500),
        retry_min: Duration::from_millis(100),
        retry_max: Duration::from_secs(1),
        ..Timing::default()
    }
}

/// Faz as vezes da conversa do grupo: só fica de pé.
const GROUP: &[u8] = b"grupo-de-mentira";

#[derive(Debug, Clone)]
struct Hold;

impl iroh::protocol::ProtocolHandler for Hold {
    async fn accept(
        &self,
        conn: iroh::endpoint::Connection,
    ) -> Result<(), iroh::protocol::AcceptError> {
        conn.closed().await;
        Ok(())
    }
}

struct Pc {
    endpoint: Endpoint,
    lookup: MemoryLookup,
    media: Media,
    leftovers: crate::door::Leftovers,
    _router: Router,
    events: Arc<Mutex<Vec<MediaEvent>>>,
    /// O que este PC vê dos outros: `(online, canal)`.
    sees: Mutex<HashMap<String, (bool, Option<String>)>>,
    here: Mutex<Option<String>>,
}

async fn endpoint(
    key: SecretKey,
    bind: &str,
    config: QuicTransportConfig,
    relay: Option<&Relay>,
) -> (Endpoint, MemoryLookup) {
    let relay = match relay {
        Some(relay) => RelayMode::Custom(relay.url().into()),
        None => RelayMode::Disabled,
    };
    let lookup = MemoryLookup::new();
    let endpoint = Endpoint::builder(presets::Minimal)
        .relay_mode(relay)
        .clear_ip_transports()
        .bind_addr(bind)
        .unwrap()
        .address_lookup(lookup.clone())
        .transport_config(config)
        .secret_key(key)
        .bind()
        .await
        .unwrap();
    (endpoint, lookup)
}

fn say(time_us: u64, data: &[u8]) -> OutSound<'_> {
    OutSound {
        time_us,
        level_db: -20.0,
        last: false,
        data,
    }
}

/// Chaves em ordem de id: a primeira é a de quem liga.
fn keys<const N: usize>() -> [SecretKey; N] {
    let mut keys = std::array::from_fn(|_| SecretKey::generate());
    keys.sort_by_key(|k: &SecretKey| k.public().to_z32());
    keys
}

impl Pc {
    async fn open(key: SecretKey, bind: &str, timing: Timing) -> Self {
        Self::open_with(key, bind, timing, transport_config(), None).await
    }

    async fn open_with(
        key: SecretKey,
        bind: &str,
        timing: Timing,
        config: QuicTransportConfig,
        relay: Option<&Relay>,
    ) -> Self {
        Self::open_full(key, bind, timing, config, relay, None).await
    }

    async fn open_full(
        key: SecretKey,
        bind: &str,
        timing: Timing,
        config: QuicTransportConfig,
        relay: Option<&Relay>,
        opener: Option<Opener>,
    ) -> Self {
        let (endpoint, lookup) = endpoint(key, bind, config, relay).await;
        let media = Media::new(endpoint.clone(), timing, opener);
        let leftovers = media.door();
        let router = Router::builder(endpoint.clone())
            .incoming_filter(leftovers.filter())
            .accept(ALPN, media.protocol())
            .accept(GROUP, Hold)
            .spawn();
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut rx = media.enable();
        let log = events.clone();
        tokio::spawn(async move {
            while let Some(event) = rx.recv().await {
                log.lock().unwrap().push(event);
            }
        });
        Self {
            endpoint,
            lookup,
            media,
            leftovers,
            _router: router,
            events,
            sees: Mutex::default(),
            here: Mutex::default(),
        }
    }

    fn id(&self) -> String {
        self.endpoint.id().to_z32()
    }

    fn addr(&self) -> SocketAddr {
        self.endpoint.bound_sockets()[0]
    }

    fn finds(&self, other: &Endpoint, at: SocketAddr) {
        self.lookup
            .add_endpoint_info(EndpointAddr::new(other.id()).with_ip_addr(at));
    }

    fn follow(&self) {
        let member = |id: String, is_me, online, channel| MemberView {
            name: id.clone(),
            id,
            avatar: None,
            banner: None,
            motion: None,
            online,
            is_me,
            channel,
            mic: true,
            cam: false,
            screen: false,
        };
        self.media.follow(|| {
            let mut list = vec![member(
                self.id(),
                true,
                true,
                self.here.lock().unwrap().clone(),
            )];
            for (id, (online, channel)) in &*self.sees.lock().unwrap() {
                list.push(member(id.clone(), false, *online, channel.clone()));
            }
            list
        });
    }

    fn enter(&self, channel: Option<&str>) {
        *self.here.lock().unwrap() = channel.map(Into::into);
        self.follow();
    }

    /// A presença conta algo de outra pessoa.
    fn see(&self, id: &str, online: bool, channel: Option<&str>) {
        let news = (online, channel.map(Into::into));
        self.sees.lock().unwrap().insert(id.into(), news);
        self.follow();
    }

    fn link_now(&self, other: &Pc) -> Arc<link::Link> {
        self.media.shared.link_with(&other.endpoint.id()).unwrap()
    }

    fn link(&self, other: &Pc) -> Option<LinkView> {
        let id = other.id();
        self.media.links().into_iter().find(|l| *l.who == *id)
    }

    fn is_up(&self, other: &Pc) -> bool {
        self.link(other).is_some_and(|l| l.state.is_up())
    }

    fn count(&self, is: impl Fn(&MediaEvent) -> bool) -> usize {
        self.events.lock().unwrap().iter().filter(|e| is(e)).count()
    }

    fn downs(&self) -> Vec<Down> {
        let events = self.events.lock().unwrap();
        let downs = events.iter().filter_map(|e| match e {
            MediaEvent::Down { why, .. } => Some(*why),
            _ => None,
        });
        downs.collect()
    }

    fn say(&self, text: &str) {
        self.media
            .send_sound(SoundTrack::Voice, say(0, text.as_bytes()))
            .unwrap();
    }

    /// Tudo o que chegou de som até agora.
    fn hear(&self) -> Vec<SoundPacket> {
        let sound = self.media.sound();
        std::iter::from_fn(|| sound.try_next().ok().flatten()).collect()
    }
}

async fn wait(what: &str, limit: Duration, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < limit, "demorou demais: {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn meet(a: &Pc, b: &Pc) {
    a.finds(&b.endpoint, b.addr());
    b.finds(&a.endpoint, a.addr());
}

/// Dois no mesmo canal, já conversando. O primeiro tem o id menor.
async fn pair(timing: Timing) -> (Pc, Pc) {
    let [a, b] = keys();
    let (ana, beto) = (Pc::open(a, V4, timing).await, Pc::open(b, V4, timing).await);
    meet(&ana, &beto);
    together(&ana, &beto).await;
    (ana, beto)
}

async fn together(ana: &Pc, beto: &Pc) {
    for (me, other) in [(ana, beto), (beto, ana)] {
        me.see(&other.id(), true, Some("geral"));
        me.enter(Some("geral"));
        me.media.start(Track::Sound(SoundTrack::Voice));
    }
    wait("os dois conectarem", PATIENCE, || {
        ana.is_up(beto) && beto.is_up(ana)
    })
    .await;
}

/// Dois com a internet de mentira no meio.
async fn far_pair(timing: Timing, there: Road, back: Road) -> (Pc, Pc, Net) {
    let [a, b] = keys();
    let (ana, beto) = (Pc::open(a, V4, timing).await, Pc::open(b, V6, timing).await);
    let net = Net::open(ana.addr(), beto.addr(), there, back);
    ana.finds(&beto.endpoint, net.for_v4);
    beto.finds(&ana.endpoint, net.for_v6);
    together(&ana, &beto).await;
    (ana, beto, net)
}

/// Fala dos dois lados até o outro ouvir algo dito agora.
async fn both_hear(ana: &Pc, beto: &Pc) {
    for (from, to) in [(ana, beto), (beto, ana)] {
        to.hear();
        wait("a voz chegar", PATIENCE, || {
            from.say("oi");
            to.hear().iter().any(|p| *p.who == *from.id())
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_voz_vai_e_volta_na_ordem_e_com_os_numeros() {
    let (ana, beto) = pair(quick()).await;
    beto.hear();
    for n in 0..20u8 {
        ana.media
            .send_sound(
                SoundTrack::Voice,
                OutSound {
                    time_us: 1_000 + u64::from(n),
                    level_db: -f32::from(n),
                    last: n % 10 == 9,
                    data: &[n; 160],
                },
            )
            .unwrap();
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    let mut got = Vec::new();
    let start = Instant::now();
    while got.len() < 20 && start.elapsed() < PATIENCE {
        got.extend(beto.hear());
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(got.len(), 20);
    for (n, packet) in got.iter().enumerate() {
        assert_eq!(*packet.who, *ana.id());
        assert_eq!(packet.seq as usize, n);
        assert_eq!(packet.time_us as usize, 1_000 + n);
        assert_eq!((-packet.level_db as usize, packet.data.len()), (n, 160));
        assert_eq!(packet.last, n % 10 == 9);
    }
    // Desligar e ligar recomeça com outra época.
    ana.media.stop(Track::Sound(SoundTrack::Voice));
    let off = ana.media.send_sound(SoundTrack::Voice, say(0, b"x"));
    assert_eq!(off, Err(MediaError::TrackOff));
    ana.media.start(Track::Sound(SoundTrack::Voice));
    ana.say("de novo");
    wait("a época nova chegar", PATIENCE, || {
        beto.hear()
            .iter()
            .any(|p| p.epoch != got[0].epoch && p.seq == 0)
    })
    .await;
    both_hear(&ana, &beto).await;
    assert_eq!(ana.link(&beto).unwrap().state, LinkState::Direct);
}

/// A chave que só os dois lados da mesma conexão calculam igual.
fn secret(pc: &Pc, other: &Pc) -> Option<[u8; 32]> {
    let link = pc.media.shared().link_with(&other.endpoint.id())?;
    let mut out = [0; 32];
    link.conn
        .export_keying_material(&mut out, b"teste", b"")
        .ok()?;
    link.conn.close_reason().is_none().then_some(out)
}

#[tokio::test(flavor = "multi_thread")]
async fn os_dois_ligando_juntos_acaba_em_uma_conexao_so() {
    let timing = Timing {
        other_first: Duration::ZERO,
        ..quick()
    };
    let (ana, beto) = pair(timing).await;
    for round in 0..25 {
        wait("ficar uma só, a mesma nos dois", PATIENCE, || {
            let mine = secret(&ana, &beto);
            mine.is_some() && mine == secret(&beto, &ana)
        })
        .await;
        both_hear(&ana, &beto).await;
        // Entra e sai rápido, cada hora um saindo primeiro.
        let (first, last) = if round % 2 == 0 {
            (&ana, &beto)
        } else {
            (&beto, &ana)
        };
        for pc in [first, last] {
            pc.enter(None);
            pc.enter(Some("geral"));
        }
    }
    wait("sossegar", PATIENCE, || {
        secret(&ana, &beto) == secret(&beto, &ana)
    })
    .await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let before = secret(&ana, &beto);
    assert!(before.is_some() && before == secret(&beto, &ana));
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        before,
        secret(&ana, &beto),
        "a conexão fica trocando sozinha"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn quem_sai_do_canal_e_cortado_na_hora() {
    let (ana, beto) = pair(quick()).await;
    both_hear(&ana, &beto).await;
    beto.hear();
    let start = Instant::now();
    // Só a presença da Ana mudou. O Beto ainda acha que está tudo igual.
    ana.see(&beto.id(), true, Some("jogatina"));
    assert!(ana.link(&beto).is_none());
    ana.say("segredo");
    wait("o Beto perder a conexão", Duration::from_secs(1), || {
        !beto.is_up(&ana)
    })
    .await;
    let took = start.elapsed();
    assert!(took < Duration::from_millis(300), "{took:?}");
    assert_eq!(beto.downs(), [Down::Left]);
    // Ele insiste, mas fica esperando a presença que não vem.
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert!(!beto.is_up(&ana));
    assert!(beto.hear().iter().all(|p| p.data != "segredo"));
    // Voltou: conecta de novo sozinho.
    ana.see(&beto.id(), true, Some("geral"));
    wait("voltar", PATIENCE, || ana.is_up(&beto) && beto.is_up(&ana)).await;
    both_hear(&ana, &beto).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conexao_que_chega_antes_da_presenca_espera_e_sem_ela_fecha() {
    let [a, b] = keys();
    let ana = Pc::open(a, V4, quick()).await;
    let beto = Pc::open(b, V4, quick()).await;
    meet(&ana, &beto);
    // A Ana já vê o Beto, e ele ainda não vê ela.
    ana.see(&beto.id(), true, Some("geral"));
    ana.enter(Some("geral"));
    beto.enter(Some("geral"));
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(!ana.is_up(&beto));
    let start = Instant::now();
    beto.see(&ana.id(), true, Some("geral"));
    wait("a que esperava valer", PATIENCE, || beto.is_up(&ana)).await;
    assert!(start.elapsed() < Duration::from_millis(300));

    // Sem presença nenhuma: fecha, e a Ana sabe por quê.
    beto.see(&ana.id(), true, None);
    let not_seen = LinkState::Failed(LinkFailure::NotSeen);
    wait("a Ana saber o motivo", PATIENCE, || {
        ana.link(&beto).is_some_and(|l| l.state == not_seen)
    })
    .await;
    assert!(beto.media.links().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_midia_de_pe_segura_quem_sumiu_da_presenca() {
    let (ana, beto) = pair(quick()).await;
    ana.see(&beto.id(), false, None);
    tokio::time::sleep(quick().hold * 2).await;
    both_hear(&ana, &beto).await;
    assert!(ana.link(&beto).unwrap().held);
    // A mídia caiu também: solta depois do prazo.
    beto.endpoint.close().await;
    wait("a Ana soltar o Beto", PATIENCE, || {
        ana.link(&beto).is_none()
    })
    .await;
    assert!(ana.downs().len() <= 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn quatro_pessoas_se_ouvem_e_uma_saindo_nao_atrapalha() {
    let mut people = Vec::new();
    for key in keys::<4>() {
        people.push(Pc::open(key, V4, quick()).await);
    }
    let each = |act: &dyn Fn(&Pc, &Pc)| {
        for a in &people {
            for b in people.iter().filter(|b| b.id() != a.id()) {
                act(a, b);
            }
        }
    };
    each(&|a, b| a.finds(&b.endpoint, b.addr()));
    each(&|a, b| a.see(&b.id(), true, Some("geral")));
    for pc in &people {
        pc.enter(Some("geral"));
        pc.media.start(Track::Sound(SoundTrack::Voice));
    }
    let all_up = |people: &[Pc], links: usize| {
        people.iter().all(|pc| {
            let up = pc.media.links().iter().filter(|l| l.state.is_up()).count();
            up == links && pc.media.links().len() == links
        })
    };
    wait("os quatro conectarem", PATIENCE, || all_up(&people, 3)).await;
    let gone = people.pop().unwrap();
    for pc in &people {
        pc.see(&gone.id(), true, None);
    }
    assert!(all_up(&people, 2));
    both_hear(&people[0], &people[2]).await;
    both_hear(&people[1], &people[0]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn controle_leva_tecla_telas_jambo_e_pedidos() {
    let (ana, beto) = pair(quick()).await;
    let screen = Track::Video(VideoTrack::Screen);
    ana.media.set_activity(true, &[beto.id()]).unwrap();
    let hit = Hit {
        at: beto.id(),
        on: VideoTrack::Screen,
        x: 0.25,
        y: 1.0,
    };
    ana.media.toss_jambo(&hit).unwrap();
    ana.media.start(screen);
    beto.media
        .watch(&ana.id(), VideoTrack::Screen, true)
        .unwrap();
    let who: Arc<str> = ana.id().into();
    wait("o Beto saber de tudo", PATIENCE, || {
        beto.count(|e| {
            *e == MediaEvent::Activity {
                who: who.clone(),
                talking: true,
                viewing: vec![beto.id()],
            }
        }) == 1
            && beto.count(|e| {
                *e == MediaEvent::Jambo {
                    who: who.clone(),
                    hit: hit.clone(),
                }
            }) == 1
            && beto.count(|e| matches!(e, MediaEvent::Sending { sending, .. } if sending.screen))
                == 1
    })
    .await;
    wait("a Ana saber que o Beto quer ver", PATIENCE, || {
        let key = MediaEvent::NeedKeyframe {
            track: VideoTrack::Screen,
            layer: Layer::Good,
        };
        ana.link(&beto)
            .is_some_and(|l| l.wants_screen && !l.wants_camera)
            && ana.count(|e| *e == key) >= 1
    })
    .await;
    let bad = Hit { x: 1.5, ..hit };
    assert_eq!(ana.media.toss_jambo(&bad), Err(MediaError::OutOfLimits));
    let nobody = SecretKey::generate().public().to_z32();
    assert_eq!(
        ana.media.watch(&nobody, VideoTrack::Screen, true),
        Err(MediaError::NotHere)
    );
}

/// Uma câmera ou tela de mentira: quadros por segundo, tamanho e quadro-chave quando pedem.
/// O quadro leva a hora de saída nos primeiros 8 bytes.
struct Fake {
    fps: u64,
    bps: u64,
    /// Quantas vezes um quadro-chave é maior que os outros.
    key_times: u64,
    layer: Layer,
}

impl Fake {
    async fn run(self, pc: Arc<Pc>, clock: Instant) {
        self.run_on(VideoTrack::Screen, pc, clock).await;
    }

    async fn run_on(self, track: VideoTrack, pc: Arc<Pc>, clock: Instant) {
        let mut ticker = tokio::time::interval(Duration::from_micros(1_000_000 / self.fps));
        let mut seen = 0;
        let mut first = true;
        loop {
            ticker.tick().await;
            let need = MediaEvent::NeedKeyframe {
                track,
                layer: self.layer,
            };
            let asks = pc.count(|e| *e == need);
            let key = first || asks > seen;
            seen = asks;
            first = false;
            let size = self.bps / 8 / self.fps * if key { self.key_times } else { 1 };
            let mut data = vec![7; (size as usize).clamp(8, MAX_FRAME_BYTES)];
            data[..8].copy_from_slice(&(clock.elapsed().as_micros() as u64).to_le_bytes());
            let frame = OutFrame {
                time_us: 0,
                key,
                data: data.into(),
            };
            let _ = pc.media.send_video(track, self.layer, frame);
        }
    }
}

/// Confere que dá pra decodificar: começa num quadro-chave e nenhum falta no meio.
fn check_playable(frames: &[VideoFrame]) {
    for (n, frame) in frames.iter().enumerate() {
        if let Some(before) = n.checked_sub(1).map(|n| &frames[n]) {
            assert!(
                before.epoch != frame.epoch || before.seq < frame.seq,
                "a sequência voltou: {:?} depois de {:?}",
                (frame.epoch, frame.seq),
                (before.epoch, before.seq)
            );
        }
        let follows = n > 0
            && frames[n - 1].seq.wrapping_add(1) == frame.seq
            && frames[n - 1].epoch == frame.epoch;
        assert!(frame.key || follows, "quadro {n} sem o anterior");
    }
}

fn drain_video(pc: &Pc, into: &mut Vec<VideoFrame>) {
    let video = pc.media.video();
    into.extend(std::iter::from_fn(|| video.try_next().ok().flatten()));
}

#[tokio::test(flavor = "multi_thread")]
async fn video_so_vai_pra_quem_assiste_e_sempre_da_pra_abrir() {
    let road = Road {
        loss: 0.03,
        delay: Duration::from_millis(20),
        jitter: Duration::from_millis(15),
        ..Road::GOOD
    };
    let (ana, beto, net) = far_pair(quick(), road, road).await;
    let ana = Arc::new(ana);
    ana.media.start(Track::Video(VideoTrack::Screen));
    let clock = Instant::now();
    for layer in [Layer::Good, Layer::Light] {
        let fake = Fake {
            fps: 30,
            // Com 3% de perda, o CUBIC não passa de uns 1,5 Mbps neste caminho.
            bps: if layer == Layer::Good {
                600_000
            } else {
                300_000
            },
            key_times: 6,
            layer,
        };
        tokio::spawn(fake.run(ana.clone(), clock));
    }
    // Ninguém vendo: não gasta internet.
    let before = net.passed();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(net.passed() - before < 20_000, "{}", net.passed() - before);

    let mut frames = Vec::new();
    beto.media
        .watch(&ana.id(), VideoTrack::Screen, true)
        .unwrap();
    // Devolve o maior tempo com a imagem parada.
    let watch_for = async |secs: u64, frames: &mut Vec<VideoFrame>| {
        let start = Instant::now();
        let (mut last, mut still) = (start, Duration::ZERO);
        while start.elapsed() < Duration::from_secs(secs) {
            let had = frames.len();
            drain_video(&beto, frames);
            still = still.max(last.elapsed());
            if frames.len() > had {
                last = Instant::now();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        still
    };
    let mut still = watch_for(4, &mut frames).await;
    assert!(frames.len() > 60, "{}", frames.len());
    assert!(frames.iter().all(|f| f.layer == Layer::Good));
    ana.media
        .serve(&beto.id(), VideoTrack::Screen, Some(Layer::Light))
        .unwrap();
    still = still.max(watch_for(3, &mut frames).await);
    assert_eq!(frames.last().unwrap().layer, Layer::Light);
    check_playable(&frames);
    // Já ficou mais de 11 s parada aqui, com internet de sobra.
    assert!(still < Duration::from_millis(1_500), "parada por {still:?}");

    beto.media
        .watch(&ana.id(), VideoTrack::Screen, false)
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = net.passed();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(net.passed() - before < 20_000, "ainda manda pra quem parou");
}

/// A banda depois de 6 s de tela a 600 kbps por este caminho. Com os prazos de verdade: com os
/// curtos dos testes, a ligação que perde tanto pode cair bem na hora de olhar.
async fn band_after(road: Road) -> u64 {
    let (ana, beto, _net) = far_pair(Timing::default(), road, road).await;
    let ana = Arc::new(ana);
    ana.media.start(Track::Video(VideoTrack::Screen));
    beto.media
        .watch(&ana.id(), VideoTrack::Screen, true)
        .unwrap();
    let fake = Fake {
        fps: 30,
        bps: 600_000,
        key_times: 6,
        layer: Layer::Good,
    };
    tokio::spawn(fake.run(ana.clone(), Instant::now()));
    tokio::time::sleep(Duration::from_secs(6)).await;
    ana.link(&beto).unwrap().bandwidth_bps.unwrap()
}

/// Tudo chega, só que embaralhado. O iroh conta uns 10% como perdidos, e a banda ia até o fundo.
#[tokio::test(flavor = "multi_thread")]
async fn pacote_fora_de_ordem_nao_e_internet_cheia() {
    let delay = Duration::from_millis(20);
    let mixed = Road {
        delay,
        jitter: Duration::from_millis(15),
        ..Road::GOOD
    };
    let lossy = Road {
        delay,
        loss: 0.25,
        ..Road::GOOD
    };
    let (mixed, lossy) = tokio::join!(band_after(mixed), band_after(lossy));
    println!("fora de ordem: {mixed} bps; perdendo 25%: {lossy} bps");
    assert!(mixed > 900_000, "{mixed} bps com 100 Mbps de sobra");
    assert!(lossy < 600_000, "{lossy} bps perdendo um em cada quatro");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_internet_cai_e_volta_sozinha() {
    let timing = Timing {
        dead: Duration::from_secs(6),
        ..quick()
    };
    let (ana, beto, net) = far_pair(timing, Road::GOOD, Road::GOOD).await;
    let ana = Arc::new(ana);
    ana.media.start(Track::Video(VideoTrack::Screen));
    beto.media
        .watch(&ana.id(), VideoTrack::Screen, true)
        .unwrap();
    let fake = Fake {
        fps: 30,
        bps: 1_000_000,
        key_times: 5,
        layer: Layer::Good,
    };
    tokio::spawn(fake.run(ana.clone(), Instant::now()));
    let mut frames = Vec::new();
    // Curta: a mesma conexão continua. Comprida: outra nasce.
    for (secs, same) in [(2.0, true), (8.0, false)] {
        both_hear(&ana, &beto).await;
        let before = secret(&ana, &beto);
        net.both(|road| road.cut = true);
        tokio::time::sleep(Duration::from_secs_f64(secs)).await;
        for (me, other) in [(&*ana, &beto), (&beto, &*ana)] {
            let state = me.link(other).unwrap().state;
            assert!(!state.is_up(), "{state:?}");
        }
        drain_video(&beto, &mut frames);
        let had = frames.len();
        net.both(|road| road.cut = false);
        let start = Instant::now();
        wait("voltar", PATIENCE, || ana.is_up(&beto) && beto.is_up(&ana)).await;
        both_hear(&ana, &beto).await;
        println!("queda de {secs} s: voltou em {:?}", start.elapsed());
        assert_eq!(before == secret(&ana, &beto), same);
        while frames.len() < had + 30 {
            assert!(start.elapsed() < PATIENCE, "a imagem não voltou");
            drain_video(&beto, &mut frames);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    check_playable(&frames);
}

#[tokio::test(flavor = "multi_thread")]
async fn quem_fecha_e_abre_o_app_volta_rapido() {
    for restarts_first in [true, false] {
        let [a, b] = keys();
        let ana = Pc::open(a.clone(), V4, quick()).await;
        let beto = Pc::open(b.clone(), V4, quick()).await;
        meet(&ana, &beto);
        together(&ana, &beto).await;
        let (stays, quits, key) = if restarts_first {
            (beto, ana, a)
        } else {
            (ana, beto, b)
        };
        // Cai sem se despedir, e abre de novo em outro endereço.
        quits.endpoint.close().await;
        let back = Pc::open(key, V4, quick()).await;
        meet(&stays, &back);
        back.see(&stays.id(), true, Some("geral"));
        back.media.start(Track::Sound(SoundTrack::Voice));
        back.enter(Some("geral"));
        wait("voltar", PATIENCE, || {
            stays.is_up(&back) && back.is_up(&stays)
        })
        .await;
        both_hear(&stays, &back).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn versao_antiga_aparece_como_precisa_atualizar() {
    let [a, b, c] = keys();
    let ana = Pc::open(b, V4, quick()).await;
    // Um de cada lado da ordem dos ids: a Ana só liga primeiro pra um deles.
    for key in [a, c] {
        let (old, _) = endpoint(
            key.clone(),
            V4,
            QuicTransportConfig::builder().build(),
            None,
        )
        .await;
        // Conhece só o gossip, como a 0.1.3.
        let gossip = iroh_gossip::Gossip::builder().spawn(old.clone());
        let router = Router::builder(old.clone())
            .accept(iroh_gossip::ALPN, gossip)
            .spawn();
        ana.finds(&old, old.bound_sockets()[0]);
        let id = old.id().to_z32();
        ana.see(&id, true, Some("geral"));
        ana.enter(Some("geral"));
        let state = || {
            let links = ana.media.links();
            links.into_iter().find(|l| *l.who == *id).map(|l| l.state)
        };
        wait("a Ana perceber", PATIENCE, || {
            state() == Some(LinkState::NeedsUpdate)
        })
        .await;
        assert_eq!(ana.media.needs_update(&id), Some(true));

        // Atualizou e abriu de novo: a versão anunciada faz tentar na hora.
        router.shutdown().await.unwrap();
        let new = Pc::open(key, V4, quick()).await;
        meet(&ana, &new);
        new.see(&ana.id(), true, Some("geral"));
        new.enter(Some("geral"));
        ana.media.heard_version(&id, Some(VERSION));
        wait("conectar depois de atualizar", PATIENCE, || ana.is_up(&new)).await;
        assert_eq!(ana.media.needs_update(&id), Some(false));
        ana.see(&id, true, None);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn recusado_por_versao_diz_quem_esta_atrasado_e_nao_pisca() {
    use LinkState::{MineIsOld, NeedsUpdate};
    let [a, b, c] = keys();
    let ana = Pc::open(b, V4, quick()).await;
    ana.enter(Some("geral"));
    let cases = [(a, VERSION + 1, MineIsOld), (c, VERSION - 1, NeedsUpdate)];
    for (key, version, expected) in cases {
        // Uma versão que trocou a mídia: só conhece a dela.
        let config = QuicTransportConfig::builder().build();
        let (other, _) = endpoint(key.clone(), V4, config, None).await;
        let media = Media::new(other.clone(), quick(), None);
        let router = Router::builder(other.clone())
            .accept(b"jambo/media/outra", media.protocol())
            .spawn();
        ana.finds(&other, other.bound_sockets()[0]);
        let id = other.id().to_z32();
        ana.see(&id, true, Some("geral"));
        ana.media.heard_version(&id, Some(version));
        let state = || {
            let links = ana.media.links();
            links.into_iter().find(|l| *l.who == *id).map(|l| l.state)
        };
        wait("a recusa chegar", PATIENCE, || state() == Some(expected)).await;
        // O anúncio se repete, e o aviso fica.
        for n in 0..60 {
            if n % 15 == 0 {
                ana.media.heard_version(&id, Some(version));
            }
            assert_eq!(state(), Some(expected), "piscou");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let theirs = expected == NeedsUpdate;
        assert_eq!(ana.media.needs_update(&id), Some(theirs));
        router.shutdown().await.unwrap();

        // Agora com a mesma versão: conecta sem esperar.
        let new = Pc::open(key, V4, quick()).await;
        meet(&ana, &new);
        new.see(&ana.id(), true, Some("geral"));
        new.enter(Some("geral"));
        ana.media.heard_version(&id, Some(VERSION));
        wait("conectar com a mesma versão", PATIENCE, || ana.is_up(&new)).await;
        ana.see(&id, true, None);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ver_telas_demais_nao_impede_de_contar_as_primeiras() {
    let (ana, beto) = pair(quick()).await;
    let many: Vec<String> = (0..=MAX_VIEWING)
        .map(|_| SecretKey::generate().public().to_z32())
        .collect();
    ana.media.set_activity(true, &many).unwrap();
    wait("o Beto saber das primeiras", PATIENCE, || {
        beto.count(|e| {
            matches!(e, MediaEvent::Activity { viewing, .. } if *viewing == many[..MAX_VIEWING])
        }) == 1
    })
    .await;
}

/// Bytes sem sentido, sempre os mesmos.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn bytes(&mut self, max: usize) -> Vec<u8> {
        let size = self.next() as usize % (max + 1);
        (0..size).map(|_| self.next() as u8).collect()
    }
}

#[test]
fn bytes_aleatorios_nao_derrubam_nenhuma_leitura() {
    let mut noise = Noise(42);
    let now = Instant::now();
    let mut video = video::VideoIn::new(now);
    video.want = true;
    for n in 0..300_000u32 {
        let mut bytes = noise.bytes(80);
        // Metade com o começo certo, pra passar da primeira conferência.
        if n % 2 == 0 {
            if let Some(first) = bytes.first_mut() {
                *first = 0x10 | (*first & 0x0f);
            }
        }
        let _ = control::decode(&bytes);
        let _ = crate::wire::open(&bytes);
        if let Ok(Some(head)) = packet::FrameHead::read(&bytes) {
            assert!(head.len <= MAX_FRAME_BYTES);
            let _ = video.check(&head, None, now);
            let _ = video.arrive(&head);
        }
        let _ = packet::read_datagram(&bytes.into());
    }
}

/// Um par no canal que se apresenta certo e depois manda o que quiser.
async fn intruder<F: Future>(
    act: impl FnOnce(iroh::endpoint::Connection, iroh::endpoint::SendStream) -> F,
) -> (Pc, Pc) {
    let [a, b, c] = keys();
    let ana = Pc::open(a, V4, quick()).await;
    let beto = Pc::open(b, V4, quick()).await;
    meet(&ana, &beto);
    together(&ana, &beto).await;
    let (bad, lookup) = endpoint(c, V4, transport_config(), None).await;
    lookup.add_endpoint_info(EndpointAddr::new(ana.endpoint.id()).with_ip_addr(ana.addr()));
    ana.see(&bad.id().to_z32(), true, Some("geral"));
    ana.media
        .watch(&bad.id().to_z32(), VideoTrack::Screen, true)
        .unwrap();

    let conn = bad.connect(ana.endpoint.id(), ALPN).await.unwrap();
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    let hello = Control::Hello(Hello { abilities: vec![] });
    control::write(&mut send, &hello).await.unwrap();
    for _ in 0..2 {
        control::read(&mut recv).await.unwrap();
    }
    act(conn.clone(), send).await;
    // A voz com o Beto continua do mesmo jeito.
    both_hear(&ana, &beto).await;
    bad.close().await;
    (ana, beto)
}

fn blamed(pc: &Pc) -> bool {
    pc.downs().contains(&Down::Failed(LinkFailure::BadData))
}

#[tokio::test(flavor = "multi_thread")]
async fn par_que_manda_lixo_perde_a_conexao_e_os_outros_nem_sentem() {
    // Datagramas sem sentido.
    let (ana, _) = intruder(|conn, send| async move {
        let _open = send;
        let mut noise = Noise(7);
        for _ in 0..5_000 {
            if conn
                .send_datagram_wait(noise.bytes(900).into())
                .await
                .is_err()
            {
                break;
            }
        }
        tokio::time::timeout(PATIENCE, conn.closed()).await.unwrap();
    })
    .await;
    wait("a Ana saber", PATIENCE, || blamed(&ana)).await;

    // Mensagem de controle do tamanho errado.
    let (ana, _) = intruder(|conn, mut send| async move {
        send.write_all(&[0xff; 64]).await.unwrap();
        tokio::time::timeout(PATIENCE, conn.closed()).await.unwrap();
    })
    .await;
    wait("a Ana saber", PATIENCE, || blamed(&ana)).await;

    // Enxurrada de mensagens certas.
    let (ana, _) = intruder(|conn, mut send| async move {
        let want = Control::Want {
            camera: true,
            screen: true,
        };
        while control::write(&mut send, &want).await.is_ok() {}
        tokio::time::timeout(PATIENCE, conn.closed()).await.unwrap();
    })
    .await;
    wait("a Ana saber", PATIENCE, || blamed(&ana)).await;

    // Streams com quadros sem sentido, sem parar.
    let (ana, _) = intruder(|conn, send| async move {
        let _open = send;
        let mut noise = Noise(9);
        while let Ok(mut stream) = conn.open_uni().await {
            let _ = stream.write_all(&noise.bytes(3_000)).await;
            let _ = stream.finish();
        }
        assert!(conn.close_reason().is_some());
    })
    .await;
    wait("a Ana saber", PATIENCE, || blamed(&ana)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn quadro_que_nunca_termina_e_tamanho_falso_nao_prendem_nada() {
    let (ana, beto) = intruder(|conn, send| async move {
        let _open = send;
        // Diz que vem 2 MiB, manda um pouco e para. Oito vezes, que é o máximo aberto.
        let mut open = Vec::new();
        for seq in 0..8 {
            let head = packet::FrameHead {
                track: VideoTrack::Screen,
                layer: Layer::Good,
                key: true,
                epoch: 1,
                seq,
                time_us: 0,
                len: MAX_FRAME_BYTES,
            };
            let mut stream = conn.open_uni().await.unwrap();
            stream.write_chunk(head.write()).await.unwrap();
            stream.write_all(&[1; 100]).await.unwrap();
            open.push(stream);
        }
        // O nono nem abre: quem recebe não deixa.
        let more = tokio::time::timeout(Duration::from_millis(500), conn.open_uni()).await;
        assert!(more.is_err());
        assert!(conn.close_reason().is_none());
    })
    .await;
    assert!(ana.is_up(&beto));
}

#[tokio::test(flavor = "multi_thread")]
async fn estranhos_ligando_nao_passam_da_fila_de_espera() {
    let timing = Timing {
        presence: Duration::from_secs(6),
        ..quick()
    };
    let ana = Pc::open(SecretKey::generate(), V4, timing).await;
    ana.enter(Some("geral"));
    // Abrir demora num PC ocupado: abre todos antes, pra os prazos correrem juntos.
    let mut strangers = Vec::new();
    for _ in 0..MAX_WAITING + 4 {
        let (stranger, lookup) =
            endpoint(SecretKey::generate(), V4, transport_config(), None).await;
        lookup.add_endpoint_info(EndpointAddr::new(ana.endpoint.id()).with_ip_addr(ana.addr()));
        strangers.push(stranger);
    }
    let mut calls = Vec::new();
    for stranger in strangers {
        let conn = stranger.connect(ana.endpoint.id(), ALPN).await.unwrap();
        calls.push((stranger, conn));
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let refused = |calls: &[(Endpoint, iroh::endpoint::Connection)]| {
        let closed = calls.iter().filter(|(_, c)| c.close_reason().is_some());
        closed.count()
    };
    assert_eq!(refused(&calls), 4);
    wait("todos serem recusados", PATIENCE, || {
        refused(&calls) == calls.len()
    })
    .await;
    assert!(ana.media.links().is_empty());
}

/// O que saiu de uma medida na bancada.
struct Measured {
    sent: usize,
    /// Atraso da voz em ms, só de ida, do menor pro maior.
    voice: Vec<f64>,
    /// O mesmo na ordem: em que segundo foi dito e quanto demorou.
    line: Vec<(f64, f64)>,
    frames: usize,
    video_bps: f64,
    /// Maior tempo sem imagem nova.
    freeze: f64,
}

impl Measured {
    fn at(&self, part: f64) -> f64 {
        let last = self.voice.len().saturating_sub(1);
        let at = (last as f64 * part).round() as usize;
        self.voice.get(at).copied().unwrap_or(f64::NAN)
    }

    /// Quantos segundos depois de `from` começa o primeiro segundo inteiro com a voz abaixo
    /// de `ms`, contando da primeira que passou disso. E quantas ainda passaram depois.
    fn settled(&self, from: f64, ms: f64) -> (f64, usize) {
        let slow = self
            .line
            .iter()
            .filter(|(at, late)| *at >= from && *late > ms);
        let slow: Vec<f64> = slow.map(|(at, _)| *at).collect();
        let Some(first) = slow.first() else {
            return (0.0, 0);
        };
        let mut last = *first;
        let run = slow.iter().take_while(|at| {
            let near = **at - last < 1.0;
            last = if near { **at } else { last };
            near
        });
        let run = run.count();
        (last - from, slow.len() - run)
    }

    /// O pedaço de `from` em diante, na mesma ordem de [`at`](Self::at).
    fn after(&self, from: f64, part: f64) -> f64 {
        let late = self.line.iter().filter(|(at, _)| *at >= from);
        let mut late: Vec<f64> = late.map(|(_, ms)| *ms).collect();
        late.sort_by(f64::total_cmp);
        let at = (late.len().max(1) - 1) as f64 * part;
        late.get(at as usize).copied().unwrap_or(f64::NAN)
    }

    fn lost(&self) -> f64 {
        100.0 * (1.0 - self.voice.len() as f64 / self.sent as f64)
    }
}

/// Quem mede atraso com vídeo espera a vez: dois ao mesmo tempo disputam o processador, e a
/// medida vira a do PC.
static MEASURING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Fala a 50 pacotes por segundo por `secs`, com ou sem uma tela pesada ao lado, e mede a
/// voz do outro lado. `follow` faz o que o app vai fazer: usar até 80% da banda estimada.
async fn measure(
    config: QuicTransportConfig,
    road: Road,
    screen_bps: Option<u64>,
    follow: bool,
    secs: u64,
) -> Measured {
    let _alone = MEASURING.lock().await;
    let [a, b] = keys();
    let timing = Timing::default();
    let back = Road {
        bps: 50_000_000,
        ..road
    };
    let ana = Pc::open_with(a, V4, timing, config.clone(), None).await;
    let beto = Pc::open_with(b, V6, timing, config, None).await;
    let net = Net::open(ana.addr(), beto.addr(), road, back);
    ana.finds(&beto.endpoint, net.for_v4);
    beto.finds(&ana.endpoint, net.for_v6);
    together(&ana, &beto).await;
    let m = measure_pair(ana, beto, screen_bps, follow, secs).await;
    drop(net);
    m
}

async fn measure_pair(
    ana: impl Into<Arc<Pc>>,
    beto: impl Into<Arc<Pc>>,
    screen_bps: Option<u64>,
    follow: bool,
    secs: u64,
) -> Measured {
    let (ana, beto) = (ana.into(), beto.into());
    let clock = Instant::now();

    let screen = screen_bps.map(|wanted| {
        ana.media.start(Track::Video(VideoTrack::Screen));
        beto.media
            .watch(&ana.id(), VideoTrack::Screen, true)
            .unwrap();
        let (ana, beto) = (ana.clone(), beto.clone());
        tokio::spawn(async move {
            let need = MediaEvent::NeedKeyframe {
                track: VideoTrack::Screen,
                layer: Layer::Good,
            };
            let mut ticker = tokio::time::interval(Duration::from_micros(16_667));
            let mut seen = 0;
            loop {
                ticker.tick().await;
                // Como o app: 1,5 s só de voz, a leve em 300 kbps até haver medida, e daí
                // até 80% dela.
                if follow && clock.elapsed() < Duration::from_millis(1_500) {
                    continue;
                }
                let bps = match ana.link(&beto).and_then(|l| l.bandwidth_bps) {
                    _ if !follow => wanted,
                    Some(band) => wanted.min((band * 8 / 10).saturating_sub(100_000).max(100_000)),
                    None => wanted.min(300_000),
                };
                let asks = ana.count(|e| *e == need);
                let key = asks > seen;
                seen = asks;
                let size = bps / 8 / 60 * if key { 8 } else { 1 };
                let frame = OutFrame {
                    time_us: clock.elapsed().as_micros() as u64,
                    key,
                    data: vec![7; (size as usize).clamp(100, MAX_FRAME_BYTES)].into(),
                };
                let _ = ana.media.send_video(VideoTrack::Screen, Layer::Good, frame);
            }
        })
    });
    // Deixa a banda se acertar antes de medir.
    let ears = beto.clone();
    let heard = std::thread::spawn(move || {
        let sound = ears.media.sound();
        let (mut late, end) = (Vec::new(), Instant::now() + Duration::from_secs(secs + 1));
        while Instant::now() < end {
            if let Ok(Some(packet)) = sound.next_within(Duration::from_millis(100)) {
                let now = clock.elapsed().as_micros() as u64;
                late.push((
                    packet.time_us,
                    now.saturating_sub(packet.time_us) as f64 / 1e3,
                ));
            }
        }
        late
    });
    let mouth = ana.clone();
    let spoken = std::thread::spawn(move || {
        let start = Instant::now();
        let mut n = 0u32;
        while start.elapsed() < Duration::from_secs(secs) {
            let now = clock.elapsed().as_micros() as u64;
            let _ = mouth
                .media
                .send_sound(SoundTrack::Voice, say(now, &[1; 160]));
            n += 1;
            std::thread::sleep((start + Duration::from_millis(20) * n) - Instant::now());
        }
        n as usize
    });
    let mut frames = Vec::new();
    let mut arrived = Vec::new();
    while !heard.is_finished() {
        let had = frames.len();
        drain_video(&beto, &mut frames);
        if frames.len() > had {
            arrived.push(Instant::now());
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    if let Some(screen) = screen {
        screen.abort();
    }
    check_playable(&frames);
    let line = heard.join().unwrap().into_iter();
    let line: Vec<(f64, f64)> = line.map(|(at, ms)| (at as f64 / 1e6, ms)).collect();
    let mut voice: Vec<f64> = line.iter().map(|(_, ms)| *ms).collect();
    voice.sort_by(f64::total_cmp);
    let bytes: usize = frames.iter().map(|f| f.data.len()).sum();
    let gaps = arrived.windows(2).map(|w| (w[1] - w[0]).as_secs_f64());
    Measured {
        sent: spoken.join().unwrap(),
        voice,
        line,
        frames: frames.len(),
        video_bps: bytes as f64 * 8.0 / (secs + 1) as f64,
        freeze: gaps.fold(0.0, f64::max),
    }
}

fn home(mbps: u64, loss: f64) -> Road {
    Road {
        bps: mbps * 1_000_000,
        delay: Duration::from_millis(20),
        jitter: Duration::from_millis(3),
        loss,
        // Um roteador comum guarda uns 250 ms.
        queue: mbps * 1_000_000 / 8 / 4,
        cut: false,
    }
}

fn congestion(name: &str) -> iroh::endpoint::QuicTransportConfigBuilder {
    use noq_proto::congestion::{Bbr3Config, CubicConfig, NewRenoConfig};
    let config = QuicTransportConfig::builder();
    match name {
        "cubic" => config.congestion_controller_factory(Arc::new(CubicConfig::default())),
        "newreno" => config.congestion_controller_factory(Arc::new(NewRenoConfig::default())),
        _ => config.congestion_controller_factory(Arc::new(Bbr3Config::default())),
    }
}

/// `cargo test -p jambo-core --release -- --ignored bancada --nocapture --test-threads 1`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn bancada_da_voz_com_tela_pesada_ao_lado() {
    println!("| envio | perda | controle | tela | voz p50 | p95 | p99 | máx | voz perdida | vídeo | quadros | trava |");
    let secs = 20;
    for (mbps, loss) in [(5, 0.0), (5, 0.02), (10, 0.0), (10, 0.02)] {
        for name in ["cubic", "newreno", "bbr3"] {
            for (label, screen, follow) in [
                ("sem", None, true),
                ("80% da banda", Some(20_000_000), true),
                ("20 Mbps sem obedecer", Some(20_000_000), false),
            ] {
                let config = congestion(name)
                    .datagram_send_buffer_size(DATAGRAM_BUFFER)
                    .build();
                let m = measure(config, home(mbps, loss), screen, follow, secs).await;
                println!(
                    "| {mbps} | {:.0}% | {name} | {label} | {:.0} | {:.0} | {:.0} | {:.0} | {:.1}% | {:.1} | {} | {:.1} s |",
                    loss * 100.0,
                    m.at(0.5),
                    m.at(0.95),
                    m.at(0.99),
                    m.at(1.0),
                    m.lost(),
                    m.video_bps / 1e6,
                    m.frames,
                    m.freeze,
                );
            }
        }
    }
}

/// Como seria sem nada disso: o iroh como vem, cada quadro num stream e a voz num datagrama.
async fn measure_plain(config: QuicTransportConfig, road: Road, secs: u64) -> Measured {
    let [a, b] = keys();
    let (ana, looks) = endpoint(a, V4, config.clone(), None).await;
    let (beto, _) = endpoint(b, V6, config, None).await;
    beto.set_alpns(vec![ALPN.to_vec()]);
    let back = Road {
        bps: 50_000_000,
        ..road
    };
    let net = Net::open(ana.bound_sockets()[0], beto.bound_sockets()[0], road, back);
    looks.add_endpoint_info(EndpointAddr::new(beto.id()).with_ip_addr(net.for_v4));
    let (there, here) = tokio::join!(ana.connect(beto.id(), ALPN), async {
        beto.accept().await.unwrap().await
    });
    let (there, here) = (there.unwrap(), here.unwrap());
    let clock = Instant::now();
    let end = clock + Duration::from_secs(secs);

    let sender = there.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_micros(16_667));
        let frame = Bytes::from(vec![7; 20_000_000 / 8 / 60]);
        while Instant::now() < end {
            ticker.tick().await;
            let Ok(mut stream) = sender.open_uni().await else {
                return;
            };
            if stream.write_chunk(frame.clone()).await.is_err() {
                return;
            }
        }
    });
    let receiver = here.clone();
    let video = tokio::spawn(async move {
        let mut frames = 0;
        while let Ok(Ok(mut stream)) =
            tokio::time::timeout(Duration::from_secs(2), receiver.accept_uni()).await
        {
            let _ = stream.read_to_end(MAX_FRAME_BYTES).await;
            frames += 1;
        }
        frames
    });
    let ears = tokio::spawn(async move {
        let mut late = Vec::new();
        while let Ok(Ok(bytes)) =
            tokio::time::timeout(Duration::from_secs(2), here.read_datagram()).await
        {
            let at = u64::from_le_bytes(bytes[..8].try_into().unwrap());
            let now = clock.elapsed().as_micros() as u64;
            late.push(now.saturating_sub(at) as f64 / 1e3);
        }
        late
    });
    let mut sent = 0u32;
    while Instant::now() < end {
        let mut packet = vec![1; 176];
        packet[..8].copy_from_slice(&(clock.elapsed().as_micros() as u64).to_le_bytes());
        let _ = there.send_datagram(packet.into());
        sent += 1;
        let next = clock + Duration::from_millis(20) * sent;
        tokio::time::sleep_until(next.into()).await;
    }
    let mut voice = ears.await.unwrap();
    voice.sort_by(f64::total_cmp);
    let frames = video.await.unwrap();
    Measured {
        sent: sent as usize,
        voice,
        line: Vec::new(),
        frames,
        video_bps: frames as f64 * 20e6 / 60.0 / secs as f64,
        freeze: f64::NAN,
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn comparacao_com_o_iroh_como_vem() {
    println!("| envio | perda | controle | voz p50 | p95 | p99 | máx | voz perdida | vídeo |");
    for (mbps, loss) in [(5, 0.0), (5, 0.02), (10, 0.0), (10, 0.02)] {
        for name in ["cubic", "newreno", "bbr3"] {
            let m = measure_plain(congestion(name).build(), home(mbps, loss), 20).await;
            println!(
                "| {mbps} | {:.0}% | {name} | {:.0} | {:.0} | {:.0} | {:.0} | {:.1}% | {:.1} |",
                loss * 100.0,
                m.at(0.5),
                m.at(0.95),
                m.at(0.99),
                m.at(1.0),
                m.lost(),
                m.video_bps / 1e6,
            );
        }
    }
}

/// O que não pode piorar: a voz do lado de uma tela pesada, num envio de 5 Mbps. Sem
/// perda, que derrubaria a tela e deixaria o teste fácil.
#[tokio::test(flavor = "multi_thread")]
async fn a_voz_nao_espera_a_tela_pesada() {
    let m = measure(transport_config(), home(5, 0.0), Some(20_000_000), true, 8).await;
    println!(
        "voz: p50 {:.0} ms, p95 {:.0} ms, {:.1}% perdida; tela {:.1} Mbps",
        m.at(0.5),
        m.at(0.95),
        m.lost(),
        m.video_bps / 1e6
    );
    // O caminho sozinho leva 20 ms.
    assert!(m.at(0.5) < 80.0, "p50 {}", m.at(0.5));
    assert!(m.at(0.95) < 200.0, "p95 {}", m.at(0.95));
    assert!(m.lost() < 8.0, "{}% perdida", m.lost());
    assert!(m.video_bps > 1_500_000.0, "{}", m.video_bps);
}

/// Dois que só se acham pelo intermediário.
async fn relayed_pair(relay: &Relay, there: &str) -> (Pc, Pc) {
    let [a, b] = keys();
    let timing = Timing::default();
    let ana = Pc::open_with(a, V4, timing, transport_config(), Some(relay)).await;
    let beto = Pc::open_with(b, there, timing, transport_config(), Some(relay)).await;
    for (me, other) in [(&ana, &beto), (&beto, &ana)] {
        let at = EndpointAddr::new(other.endpoint.id()).with_relay_url(relay.url());
        me.lookup.add_endpoint_info(at);
    }
    together(&ana, &beto).await;
    (ana, beto)
}

fn state(me: &Pc, other: &Pc) -> Option<LinkState> {
    me.link(other).map(|l| l.state)
}

const FREE: Limits = Limits {
    bps: 50_000_000,
    delay: Duration::from_millis(30),
};

#[tokio::test(flavor = "multi_thread")]
async fn sem_caminho_direto_a_conversa_vai_pelo_intermediario() {
    let relay = Relay::open(FREE);
    // Um só tem IPv4 e o outro só IPv6: não há caminho direto.
    let (ana, beto) = relayed_pair(&relay, V6).await;
    wait("aparecer o intermediário", PATIENCE, || {
        state(&ana, &beto) == Some(LinkState::Relayed)
            && state(&beto, &ana) == Some(LinkState::Relayed)
    })
    .await;
    let before = relay.passed();
    both_hear(&ana, &beto).await;
    assert!(relay.passed() > before);
    wait("medir a ida e volta", PATIENCE, || {
        ana.link(&beto).unwrap().rtt_ms.is_some_and(|ms| ms >= 55)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn comeca_pelo_intermediario_e_passa_pro_direto() {
    let relay = Relay::open(FREE);
    let (ana, beto) = relayed_pair(&relay, V4).await;
    wait("achar o caminho direto", PATIENCE, || {
        state(&ana, &beto) == Some(LinkState::Direct)
            && state(&beto, &ana) == Some(LinkState::Direct)
    })
    .await;
    both_hear(&ana, &beto).await;
    assert!(ana.downs().is_empty() && beto.downs().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn o_direto_cai_e_a_conversa_segue_pelo_intermediario() {
    let (ana, beto, net, _relay) = two_ways(true).await;
    let reserve = |me: &Pc, other: &Pc| me.link_now(other).has_spare();
    wait("abrir a reserva", PATIENCE, || {
        reserve(&ana, &beto) && reserve(&beto, &ana)
    })
    .await;
    let took = direct_dies(&ana, &beto, &net).await;
    println!("do direto pro intermediário em {took:?}");
    assert!(took < Duration::from_millis(2_500), "{took:?}");
    assert!(ana.downs().is_empty() && beto.downs().is_empty());
}

/// Uma conexão que nasce antes de o intermediário estar pronto não tem caminho de reserva. Ela
/// é refeita sem a conversa cair.
#[tokio::test(flavor = "multi_thread")]
async fn quem_nasceu_sem_reserva_ganha_uma_antes_de_o_direto_cair() {
    let (ana, beto, net, _relay) = two_ways(false).await;
    let reserve = |me: &Pc, other: &Pc| me.link_now(other).has_spare();
    wait("ganhar uma reserva", PATIENCE, || {
        reserve(&ana, &beto) && reserve(&beto, &ana)
    })
    .await;
    let took = direct_dies(&ana, &beto, &net).await;
    println!("do direto pro intermediário, com a reserva atrasada, em {took:?}");
    assert!(took < Duration::from_millis(2_500), "{took:?}");
    assert!(ana.downs().is_empty() && beto.downs().is_empty());
}

/// Dois que se alcançam direto e pelo intermediário. `ready` espera ele antes de ligar.
async fn two_ways(ready: bool) -> (Pc, Pc, Net, Relay) {
    let relay = Relay::open(FREE);
    let [a, b] = keys();
    let timing = Timing::default();
    let ana = Pc::open_with(a, V4, timing, transport_config(), Some(&relay)).await;
    let beto = Pc::open_with(b, V6, timing, transport_config(), Some(&relay)).await;
    // Sem `ready`, os dois já estão ligados quando o intermediário começa a atender.
    relay.hold(!ready);
    if ready {
        ana.endpoint.online().await;
        beto.endpoint.online().await;
    }
    let net = Net::open(ana.addr(), beto.addr(), Road::GOOD, Road::GOOD);
    for (me, other, at) in [(&ana, &beto, net.for_v4), (&beto, &ana, net.for_v6)] {
        let addr = EndpointAddr::new(other.endpoint.id())
            .with_relay_url(relay.url())
            .with_ip_addr(at);
        me.lookup.add_endpoint_info(addr);
        // Como o roteador de casa: cada um anuncia o endereço por onde o outro chega.
        other.endpoint.add_external_addr(at).await;
    }
    together(&ana, &beto).await;
    wait("ir direto", PATIENCE, || {
        state(&ana, &beto) == Some(LinkState::Direct)
    })
    .await;
    relay.hold(false);
    (ana, beto, net, relay)
}

/// Corta o caminho direto e conta quanto a conversa demora a voltar pelo outro.
async fn direct_dies(ana: &Pc, beto: &Pc, net: &Net) -> Duration {
    net.both(|road| road.cut = true);
    let start = Instant::now();
    wait("passar pro intermediário", PATIENCE, || {
        state(ana, beto) == Some(LinkState::Relayed) && state(beto, ana) == Some(LinkState::Relayed)
    })
    .await;
    let took = start.elapsed();
    assert!(!ana.link(beto).unwrap().same_network);
    both_hear(ana, beto).await;
    took
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "demora minutos e mostra números"]
async fn bancada_so_pelo_intermediario() {
    println!("| limite | tela | voz p50 | p95 | p99 | máx | voz perdida | vídeo | trava |");
    for mbps in [1, 3, 10] {
        for (label, screen, follow) in [
            ("sem", None, true),
            ("leve, 1 Mbps", Some(1_000_000), true),
            ("80% da banda", Some(20_000_000), true),
        ] {
            let relay = Relay::open(Limits {
                bps: mbps * 1_000_000,
                delay: Duration::from_millis(30),
            });
            let (ana, beto) = relayed_pair(&relay, V6).await;
            let m = measure_pair(ana, beto, screen, follow, 20).await;
            println!(
                "| {mbps} | {label} | {:.0} | {:.0} | {:.0} | {:.0} | {:.1}% | {:.1} | {:.1} s |",
                m.at(0.5),
                m.at(0.95),
                m.at(0.99),
                m.at(1.0),
                m.lost(),
                m.video_bps / 1e6,
                m.freeze,
            );
        }
    }
}
