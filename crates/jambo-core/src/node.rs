//! Liga o PC ao grupo.
//!
//! O [`Node`] abre um endpoint do iroh, entra no tópico do grupo pelo gossip e
//! usa a DHT do BitTorrent (via `distributed-topic-tracker`) pra achar os
//! outros PCs só com o código do grupo. Nenhum servidor nosso entra no
//! caminho: a DHT é pública e os servidores de reserva do iroh só repassam
//! pacotes quando a conexão direta não rola.
//!
//! Por cima disso o nó:
//! - anuncia a própria presença a cada [`HEARTBEAT_SECS`] segundos;
//! - manda nome e foto de tempos em tempos e quando chega alguém novo;
//! - espalha o nome do grupo e os canais, e funde o que chega dos outros;
//! - repassa pro front as mensagens do WebRTC endereçadas a este PC;
//! - se a conexão com o grupo cair, refaz sozinho, esperando cada vez mais
//!   entre as tentativas (de [`RETRY_MIN_SECS`] até [`RETRY_MAX_SECS`]);
//! - enquanto ninguém responde pela DHT, tenta também falar direto com quem
//!   já apareceu antes, pelo id guardado no disco;
//! - testa o servidor de reserva e a DHT, pra tela de diagnóstico;
//! - confere a hora do PC, e recomeça a busca se ela for acertada.
//!
//! Tudo o que muda sai como um [`CoreEvent`] no canal devolvido por
//! [`Node::start`].

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use distributed_topic_tracker::{
    AutoDiscoveryGossip, Config, GossipReceiver, GossipSender, RecordPublisher, TopicId,
};
use iroh::{endpoint::presets, protocol::Router, Endpoint, PublicKey, SecretKey};
use iroh_gossip::Gossip;
use tokio::sync::{mpsc, Notify};

use crate::{
    channels::{GroupState, Stamp},
    clock::{self, JumpDetector},
    config::{
        self, HEARTBEAT_SECS, MAX_AVATAR_BYTES, MAX_GOSSIP_MESSAGE_BYTES,
        PROFILE_EVERY_N_HEARTBEATS, RETRY_MAX_SECS, RETRY_MIN_SECS,
    },
    error::{CoreError, Result},
    identity,
    neighbors::{next_step, Neighbors, Step},
    presence::PresenceBook,
    store::{KnownMember, KnownMembers, SavedProfile, Store},
    views::{CheckState, GroupView, MemberView, NetReport, NetStatus, ProfileView, SignalFrom},
    wire::{self, Message, Presence, Profile, Signal},
};

/// Quanto esperar o servidor de reserva responder no diagnóstico.
const RELAY_CHECK_SECS: u64 = 15;

/// Quanto esperar a DHT responder no diagnóstico. No Windows o cliente às
/// vezes leva mais de 20 s só pra começar (resolvendo os nós de entrada).
const DHT_CHECK_SECS: u64 = 45;

/// De quanto em quanto tempo conferir a hora do PC quando ela está certa.
const CLOCK_CHECK_SECS: u64 = 10 * 60;

/// De quanto em quanto tempo conferir a hora errada ou ainda desconhecida,
/// pra perceber logo quando a pessoa acertar.
const CLOCK_RETRY_SECS: u64 = 30;

/// De quanto em quanto tempo, sem ninguém conectado, tentar falar direto
/// com quem já apareceu antes.
const KNOWN_PEERS_EVERY_SECS: u64 = 20;

/// O que o nó precisa pra começar.
#[derive(Debug, Clone)]
pub struct NodeConfig {
    /// Pasta onde ficam a chave, o perfil e os membros conhecidos.
    pub data_dir: PathBuf,
    /// Segredo do grupo. Quem tem o mesmo código se encontra. `None` usa o
    /// que a pessoa digitou e ficou salvo; sem nenhum, o nó espera.
    pub group_code: Option<String>,
}

impl NodeConfig {
    /// Usa o código do grupo salvo no PC (digitado na tela de entrada).
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            group_code: None,
        }
    }
}

/// Avisos que o nó manda pra camada de cima.
#[derive(Debug, Clone)]
pub enum CoreEvent {
    /// A lista de membros mudou.
    Presence(Vec<MemberView>),
    /// Chegou uma mensagem do WebRTC pra este PC.
    Signal(SignalFrom),
    /// O estado da conexão com o grupo mudou.
    Net(NetStatus),
    /// O diagnóstico da conexão mudou.
    Report(NetReport),
    /// O nome do grupo ou os canais mudaram.
    Group(GroupView),
}

/// Estado local: o que este PC anuncia.
#[derive(Debug, Default)]
struct Local {
    profile: SavedProfile,
    channel: Option<String>,
    mic: bool,
    cam: bool,
    screen: bool,
}

struct Inner {
    key: SecretKey,
    id: String,
    /// Código do grupo em uso. `None` até a pessoa digitar.
    group_code: Mutex<Option<String>>,
    /// Avisa a conexão que o código mudou (entrar no grupo pela primeira vez
    /// ou trocar de grupo).
    code_changed: Notify,
    store: Store,
    local: Mutex<Local>,
    book: Mutex<PresenceBook>,
    known: Mutex<KnownMembers>,
    group: Mutex<GroupState>,
    endpoint: Endpoint,
    gossip: Gossip,
    /// Por onde mandar pro grupo. `None` enquanto a conexão é refeita.
    sender: Mutex<Option<GossipSender>>,
    events: mpsc::UnboundedSender<CoreEvent>,
    seq: AtomicU64,
    /// Quantos amigos estão conectados direto. Quem conta é o [`receive_loop`].
    neighbors: AtomicUsize,
    report: Mutex<NetReport>,
    /// Recomeça a busca na hora ("tentar de novo"), sem esperar.
    wake: Notify,
    /// Pede pra conferir a hora do PC agora.
    check_clock: Notify,
    /// Quando o nó abriu. Base do contador que só anda pra frente.
    started: Instant,
    closed: AtomicBool,
    router: Router,
}

/// Este PC na rede do grupo. Barato de clonar.
#[derive(Clone)]
pub struct Node {
    inner: Arc<Inner>,
}

impl Node {
    /// Abre a conexão, entra no grupo e começa a anunciar presença.
    ///
    /// Não espera achar ninguém: quem abre o app primeiro fica online
    /// sozinho, e os outros aparecem conforme chegam.
    pub async fn start(cfg: NodeConfig) -> Result<(Node, mpsc::UnboundedReceiver<CoreEvent>)> {
        let (events, rx) = mpsc::unbounded_channel();
        let _ = events.send(CoreEvent::Net(NetStatus::Starting));

        let key = identity::load_or_create(&cfg.data_dir)?;
        let store = Store::new(&cfg.data_dir);
        let profile = store.load_profile();
        let known = store.load_members();
        let group = store.load_group();

        let endpoint = Endpoint::builder(presets::N0)
            .secret_key(key.clone())
            .bind()
            .await
            .map_err(network)?;
        let gossip = Gossip::builder()
            .max_message_size(MAX_GOSSIP_MESSAGE_BYTES)
            .spawn(endpoint.clone());
        let router = Router::builder(endpoint.clone())
            .accept(iroh_gossip::ALPN, gossip.clone())
            .spawn();

        let group_code = cfg.group_code.or_else(|| profile.group_code.clone());
        let inner = Arc::new(Inner {
            id: key.public().to_z32(),
            key,
            group_code: Mutex::new(group_code),
            code_changed: Notify::new(),
            store,
            local: Mutex::new(Local {
                profile,
                mic: true,
                ..Local::default()
            }),
            book: Mutex::new(PresenceBook::from_known(&known)),
            known: Mutex::new(known),
            group: Mutex::new(group),
            endpoint,
            gossip,
            sender: Mutex::new(None),
            events,
            seq: AtomicU64::new(0),
            neighbors: AtomicUsize::new(0),
            report: Mutex::new(NetReport {
                status: NetStatus::Starting,
                relay: CheckState::Pending,
                relay_url: None,
                dht: CheckState::Pending,
                dht_nodes: 0,
                clock: CheckState::Pending,
                clock_offset_secs: None,
                neighbors: 0,
                reconnects: 0,
                retry_in_secs: None,
                last_error: None,
            }),
            wake: Notify::new(),
            check_clock: Notify::new(),
            started: Instant::now(),
            closed: AtomicBool::new(false),
            router,
        });
        inner.emit_presence();
        inner.emit_group();

        tokio::spawn(connect_loop(inner.clone()));
        tokio::spawn(heartbeat_loop(inner.clone()));
        tokio::spawn(check_relay(inner.clone()));
        tokio::spawn(check_dht(inner.clone()));
        tokio::spawn(clock_loop(inner.clone()));

        tracing::info!(id = %inner.id, "nó iniciado");
        Ok((Node { inner }, rx))
    }

    /// Id deste PC.
    pub fn id(&self) -> &str {
        &self.inner.id
    }

    /// O próprio perfil.
    pub fn profile(&self) -> ProfileView {
        let local = self.inner.local.lock().unwrap();
        ProfileView {
            id: self.inner.id.clone(),
            name: local.profile.name.clone(),
            avatar: local.profile.avatar.clone(),
            group_code: local.profile.group_code.clone(),
        }
    }

    /// Salva nome e foto e avisa o grupo.
    pub async fn save_profile(&self, name: String, avatar: Option<String>) -> Result<ProfileView> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(CoreError::EmptyName);
        }
        if let Some(a) = &avatar {
            if a.len() > MAX_AVATAR_BYTES {
                return Err(CoreError::AvatarTooBig {
                    max: MAX_AVATAR_BYTES / 1024,
                });
            }
            if !config::is_valid_avatar(a) {
                return Err(CoreError::InvalidAvatar);
            }
        }
        {
            let mut local = self.inner.local.lock().unwrap();
            let profile = SavedProfile {
                name: Some(name),
                avatar,
                group_code: local.profile.group_code.clone(),
            };
            self.inner.store.save_profile(&profile)?;
            local.profile = profile;
        }
        self.inner.announce(true).await;
        self.inner.emit_presence();
        Ok(self.profile())
    }

    /// Guarda o código do grupo e entra nele. Trocar de código troca de grupo:
    /// canais, membros conhecidos e presença do grupo antigo são esquecidos.
    /// Digitar o mesmo código recomeça a busca.
    pub async fn set_group_code(&self, code: String) -> Result<ProfileView> {
        let code = config::clean_group_code(&code)?;
        let switched = {
            let mut local = self.inner.local.lock().unwrap();
            let old = local.profile.group_code.clone();
            if old.as_deref() == Some(code.as_str()) {
                self.inner.search_again("mesmo código digitado de novo");
                return Ok(ProfileView {
                    id: self.inner.id.clone(),
                    name: local.profile.name.clone(),
                    avatar: local.profile.avatar.clone(),
                    group_code: old,
                });
            }
            let mut profile = local.profile.clone();
            profile.group_code = Some(code.clone());
            self.inner.store.save_profile(&profile)?;
            local.profile = profile;
            if old.is_some() {
                local.channel = None;
                local.cam = false;
                local.screen = false;
            }
            old.is_some()
        };
        if switched {
            self.inner.forget_group()?;
        }
        *self.inner.group_code.lock().unwrap() = Some(code);
        self.inner.code_changed.notify_one();
        tracing::info!(trocou = switched, "código do grupo definido");
        self.inner.emit_group();
        self.inner.emit_presence();
        Ok(self.profile())
    }

    /// Entra num canal de voz, pelo id.
    pub async fn join_channel(&self, channel: String) -> Result<()> {
        if !self.inner.group.lock().unwrap().is_live(&channel) {
            return Err(CoreError::UnknownChannel(channel));
        }
        self.inner.local.lock().unwrap().channel = Some(channel);
        self.inner.announce(false).await;
        self.inner.emit_presence();
        Ok(())
    }

    /// Sai do canal de voz.
    pub async fn leave_channel(&self) {
        {
            let mut local = self.inner.local.lock().unwrap();
            local.channel = None;
            local.cam = false;
            local.screen = false;
        }
        self.inner.announce(false).await;
        self.inner.emit_presence();
    }

    /// Atualiza microfone, câmera e tela.
    pub async fn set_media(&self, mic: bool, cam: bool, screen: bool) {
        {
            let mut local = self.inner.local.lock().unwrap();
            local.mic = mic;
            local.cam = cam;
            local.screen = screen;
        }
        self.inner.announce(false).await;
        self.inner.emit_presence();
    }

    /// Manda uma mensagem do WebRTC pra um membro.
    pub async fn send_signal(&self, to: &str, payload: String) -> Result<()> {
        let to = PublicKey::from_z32(to).map_err(|_| CoreError::BadMemberId)?;
        let message = Message::Signal(Signal {
            seq: self.inner.next_seq(),
            to: *to.as_bytes(),
            payload,
        });
        self.inner.broadcast(&message).await;
        Ok(())
    }

    /// Nome do grupo e canais.
    pub fn group(&self) -> GroupView {
        self.inner.group_view()
    }

    /// Cria um canal de voz e avisa o grupo. Devolve o id do canal.
    pub async fn create_channel(&self, name: String) -> Result<String> {
        let stamp = self.inner.stamp();
        let id = self.inner.group.lock().unwrap().create(&name, stamp)?;
        self.inner.group_changed().await?;
        Ok(id)
    }

    /// Troca o nome de um canal.
    pub async fn rename_channel(&self, id: String, name: String) -> Result<()> {
        let stamp = self.inner.stamp();
        self.inner.group.lock().unwrap().rename(&id, &name, stamp)?;
        self.inner.group_changed().await
    }

    /// Apaga um canal. Quem estava nele (inclusive você) sai.
    pub async fn delete_channel(&self, id: String) -> Result<()> {
        let stamp = self.inner.stamp();
        self.inner.group.lock().unwrap().delete(&id, stamp)?;
        let was_inside = self.inner.local.lock().unwrap().channel.as_deref() == Some(id.as_str());
        if was_inside {
            self.leave_channel().await;
        }
        self.inner.group_changed().await
    }

    /// Troca o nome do grupo.
    pub async fn rename_group(&self, name: String) -> Result<()> {
        let stamp = self.inner.stamp();
        self.inner
            .group
            .lock()
            .unwrap()
            .rename_group(&name, stamp)?;
        self.inner.group_changed().await
    }

    /// A lista atual de membros.
    pub fn members(&self) -> Vec<MemberView> {
        self.inner.snapshot()
    }

    /// O estado atual da conexão.
    pub fn status(&self) -> NetStatus {
        self.inner.report.lock().unwrap().status
    }

    /// O diagnóstico atual da conexão.
    pub fn report(&self) -> NetReport {
        self.inner.report.lock().unwrap().clone()
    }

    /// Refaz os testes do diagnóstico e, se ninguém estiver conectado,
    /// recomeça a busca do zero agora em vez de esperar.
    pub fn recheck(&self) {
        let inner = self.inner.clone();
        tokio::spawn(async move {
            // Faz o iroh olhar a rede de novo (trocou de Wi-Fi, ligou VPN).
            inner.endpoint.network_change().await;
            check_relay(inner).await;
        });
        tokio::spawn(check_dht(self.inner.clone()));
        self.inner.check_clock.notify_one();
        self.inner.search_again("pedido da pessoa");
    }

    /// Fecha as conexões. Chamado quando o app fecha.
    pub async fn shutdown(&self) {
        self.inner.closed.store(true, Ordering::Relaxed);
        self.inner.wake.notify_one();
        if let Err(err) = self.inner.router.shutdown().await {
            tracing::warn!("erro ao fechar a rede: {err}");
        }
    }
}

impl Inner {
    /// Número de sequência sempre crescente, mesmo depois de reiniciar o app.
    fn next_seq(&self) -> u64 {
        let floor = now_ms() * 1000;
        let mut current = self.seq.load(Ordering::Relaxed);
        loop {
            let next = current.max(floor) + 1;
            match self
                .seq
                .compare_exchange(current, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return next,
                Err(seen) => current = seen,
            }
        }
    }

    /// Carimbo de uma mudança feita aqui, pros canais.
    fn stamp(&self) -> Stamp {
        Stamp::new(now_ms(), &self.id)
    }

    /// Anuncia a presença e, se pedido, o perfil. Só depois da tela de
    /// entrada, quando já existe um nome.
    async fn announce(&self, with_profile: bool) {
        let messages = {
            let local = self.local.lock().unwrap();
            let Some(name) = local.profile.name.clone() else {
                return;
            };
            let mut messages = vec![Message::Presence(Presence {
                seq: self.next_seq(),
                channel: local.channel.clone(),
                mic: local.mic,
                cam: local.cam,
                screen: local.screen,
            })];
            if with_profile {
                messages.push(Message::Profile(Profile {
                    seq: self.next_seq(),
                    name,
                    avatar: local.profile.avatar.clone(),
                }));
            }
            messages
        };
        for message in &messages {
            self.broadcast(message).await;
        }
    }

    /// Manda o nome do grupo e os canais pra quem estiver conectado.
    async fn announce_group(&self) {
        let state = self.group.lock().unwrap().clone();
        self.broadcast(&Message::Group(state)).await;
    }

    /// Salva, mostra e espalha uma mudança feita aqui nos canais.
    async fn group_changed(&self) -> Result<()> {
        let state = self.group.lock().unwrap().clone();
        self.store.save_group(&state)?;
        self.emit_group();
        self.emit_presence();
        self.announce_group().await;
        Ok(())
    }

    async fn broadcast(&self, message: &Message) {
        let Some(sender) = self.sender.lock().unwrap().clone() else {
            return;
        };
        match wire::seal(&self.key, message) {
            Ok(bytes) => {
                if let Err(err) = sender.broadcast(bytes).await {
                    tracing::debug!("não consegui enviar ao grupo: {err}");
                }
            }
            Err(err) => tracing::warn!("não consegui montar a mensagem: {err}"),
        }
    }

    /// Trata uma mensagem que chegou do gossip.
    fn on_message(&self, bytes: &[u8]) {
        let (from, message) = match wire::open(bytes) {
            Ok(opened) => opened,
            Err(err) => {
                tracing::debug!("mensagem descartada: {err}");
                return;
            }
        };
        let from = from.to_z32();
        if from == self.id {
            return;
        }
        let now = self.steady_ms();
        match message {
            Message::Presence(presence) => {
                let changed = self
                    .book
                    .lock()
                    .unwrap()
                    .apply_presence(&from, presence, now);
                if changed {
                    self.emit_presence();
                }
            }
            Message::Profile(profile) => {
                if profile
                    .avatar
                    .as_ref()
                    .is_some_and(|a| !config::is_valid_avatar(a))
                {
                    tracing::debug!(%from, "foto inválida descartada");
                    return;
                }
                let changed = self.book.lock().unwrap().apply_profile(&from, profile, now);
                if changed {
                    self.remember(&from);
                    self.emit_presence();
                }
            }
            Message::Signal(signal) => {
                if signal.to == *self.key.public().as_bytes() {
                    let _ = self.events.send(CoreEvent::Signal(SignalFrom {
                        from,
                        payload: signal.payload,
                    }));
                }
            }
            Message::Group(theirs) => {
                let merged = {
                    let mut mine = self.group.lock().unwrap();
                    mine.merge(&theirs, now_ms()).then(|| mine.clone())
                };
                if let Some(state) = merged {
                    if let Err(err) = self.store.save_group(&state) {
                        tracing::warn!("não consegui salvar os canais: {err}");
                    }
                    self.emit_group();
                    self.emit_presence();
                }
            }
        }
    }

    /// Guarda nome e foto de um membro, pra mostrar mesmo offline.
    fn remember(&self, id: &str) {
        let Some((name, avatar)) = self.book.lock().unwrap().profile_of(id) else {
            return;
        };
        let mut known = self.known.lock().unwrap();
        known.insert(
            id.to_owned(),
            KnownMember {
                name,
                avatar,
                last_seen_ms: now_ms(),
            },
        );
        if let Err(err) = self.store.save_members(&known) {
            tracing::warn!("não consegui salvar os membros: {err}");
        }
    }

    /// Esquece o grupo antigo ao trocar de código.
    fn forget_group(&self) -> Result<()> {
        let group = GroupState::default();
        self.store.save_group(&group)?;
        *self.group.lock().unwrap() = group;
        let known = KnownMembers::new();
        self.store.save_members(&known)?;
        *self.known.lock().unwrap() = known;
        *self.book.lock().unwrap() = PresenceBook::default();
        Ok(())
    }

    /// Recomeça a busca do grupo do zero, se ninguém estiver conectado. Com
    /// alguém conectado não mexe: derrubaria quem já está conversando.
    fn search_again(&self, reason: &str) {
        if self.neighbors.load(Ordering::Relaxed) > 0 {
            return;
        }
        tracing::info!(motivo = reason, "recomeçando a busca do grupo");
        self.wake.notify_one();
    }

    /// Milissegundos desde que o nó abriu: não muda se a hora do PC mudar.
    fn steady_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    /// Ids de quem já apareceu antes, pra tentar falar direto.
    fn known_peers(&self) -> Vec<PublicKey> {
        self.known
            .lock()
            .unwrap()
            .keys()
            .filter(|id| **id != self.id)
            .filter_map(|id| PublicKey::from_z32(id).ok())
            .collect()
    }

    fn me(&self) -> MemberView {
        let local = self.local.lock().unwrap();
        MemberView {
            id: self.id.clone(),
            name: local.profile.name.clone().unwrap_or_else(|| "Você".into()),
            avatar: local.profile.avatar.clone(),
            online: true,
            is_me: true,
            channel: local.channel.clone(),
            mic: local.mic,
            cam: local.cam,
            screen: local.screen,
        }
    }

    fn snapshot(&self) -> Vec<MemberView> {
        let me = self.me();
        self.book.lock().unwrap().snapshot(me)
    }

    fn group_view(&self) -> GroupView {
        let group = self.group.lock().unwrap();
        GroupView {
            name: group.name.value.clone(),
            channels: group.views(),
        }
    }

    fn emit_presence(&self) {
        let _ = self.events.send(CoreEvent::Presence(self.snapshot()));
    }

    fn emit_group(&self) {
        let _ = self.events.send(CoreEvent::Group(self.group_view()));
    }

    /// Muda o diagnóstico e avisa o front. O estado também sai sozinho no
    /// evento `Net`, que a barra de canais usa.
    fn update_report(&self, change: impl FnOnce(&mut NetReport)) {
        let (report, status_changed) = {
            let mut report = self.report.lock().unwrap();
            let before = report.status;
            change(&mut report);
            report.neighbors = self.neighbors.load(Ordering::Relaxed) as u32;
            (report.clone(), before != report.status)
        };
        if status_changed {
            tracing::info!(
                estado = ?report.status,
                vizinhos = report.neighbors,
                tentativas = report.reconnects,
                "conexão com o grupo mudou"
            );
            let _ = self.events.send(CoreEvent::Net(report.status));
        }
        let _ = self.events.send(CoreEvent::Report(report));
    }

    fn set_status(&self, status: NetStatus) {
        self.update_report(|r| {
            r.status = status;
            if status != NetStatus::Offline {
                r.retry_in_secs = None;
            }
        });
    }

    /// Guarda quantos vizinhos há e acerta o estado da conexão com isso.
    fn set_neighbors(&self, neighbors: &Neighbors) {
        let count = neighbors.len();
        self.neighbors.store(count, Ordering::Relaxed);
        self.set_status(if count > 0 {
            NetStatus::Connected
        } else {
            NetStatus::Searching
        });
    }

    /// Conta tudo pra quem acabou de chegar, que ainda não sabe nosso nome
    /// nem os canais.
    async fn greet(&self) {
        self.announce(true).await;
        self.announce_group().await;
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }
}

/// Entra no tópico do grupo, com a DHT procurando os outros em segundo plano.
async fn join_group(inner: &Inner, code: &str) -> Result<(GossipSender, GossipReceiver)> {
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
async fn connect_loop(inner: Arc<Inner>) {
    let mut backoff = RETRY_MIN_SECS;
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
                inner.announce(true).await;

                let started = Instant::now();
                let helper = tokio::spawn(known_peers_loop(inner.clone(), sender));
                let end = receive_loop(&inner, receiver).await;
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
enum End {
    /// O app está fechando.
    Closed,
    /// A pessoa trocou o código do grupo ou a busca foi recomeçada.
    Restart,
    /// O tópico caiu, com o motivo.
    Failed(String),
}

/// Ouve o grupo até o tópico fechar ou o código mudar. Atrasar a leitura não
/// derruba nada: relê os vizinhos e segue.
async fn receive_loop(inner: &Arc<Inner>, mut receiver: GossipReceiver) -> End {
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
            Step::Message(message) => inner.on_message(&message.content),
            Step::Up(peer) => {
                tracing::info!(%peer, "amigo conectado");
                neighbors.up(peer);
                inner.set_neighbors(&neighbors);
                inner.greet().await;
            }
            Step::Down(peer) => {
                tracing::info!(%peer, "amigo desconectado");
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
                        inner.greet().await;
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

async fn heartbeat_loop(inner: Arc<Inner>) {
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
        inner.announce(full).await;
        if full {
            inner.announce_group().await;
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

/// Confere a hora do PC ao abrir e de tempos em tempos.
async fn clock_loop(inner: Arc<Inner>) {
    while !inner.is_closed() {
        let offset = clock::offset_secs().await;
        let before = inner.report.lock().unwrap().clock;
        if let Some(offset) = offset {
            let state = clock::state(offset);
            if state != before {
                tracing::info!(estado = ?state, segundos = offset, "teste do relógio");
            }
            inner.update_report(|r| {
                r.clock = state;
                r.clock_offset_secs = Some(offset.clamp(i32::MIN.into(), i32::MAX.into()) as i32);
            });
        } else {
            // Ficar sem resposta não muda o que já se sabe da hora.
            tracing::debug!("nenhum servidor de hora respondeu");
        }
        let wait = match inner.report.lock().unwrap().clock {
            CheckState::Ok => CLOCK_CHECK_SECS,
            _ => CLOCK_RETRY_SECS,
        };
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(wait)) => {}
            _ = inner.check_clock.notified() => {}
        }
    }
}

/// Testa se o servidor de reserva do iroh respondeu. Se respondeu, a
/// internet funciona e, no pior caso, os amigos conseguem falar por ele.
async fn check_relay(inner: Arc<Inner>) {
    inner.update_report(|r| r.relay = CheckState::Pending);
    let online = tokio::time::timeout(
        Duration::from_secs(RELAY_CHECK_SECS),
        inner.endpoint.online(),
    )
    .await;
    let url = inner
        .endpoint
        .addr()
        .relay_urls()
        .next()
        .map(|u| u.to_string());
    inner.update_report(|r| {
        r.relay = if online.is_ok() {
            CheckState::Ok
        } else {
            CheckState::Failed
        };
        r.relay_url = url;
        tracing::info!(estado = ?r.relay, servidor = ?r.relay_url, "teste do servidor de reserva");
    });
}

/// Testa se a DHT do BitTorrent responde nesta rede, com um cliente à parte.
/// Se não responder, o provável é firewall, roteador ou provedor barrando
/// UDP.
async fn check_dht(inner: Arc<Inner>) {
    inner.update_report(|r| r.dht = CheckState::Pending);
    let result = tokio::time::timeout(Duration::from_secs(DHT_CHECK_SECS), async {
        let dht = mainline::Dht::client().map_err(network)?.as_async();
        let ok = dht.bootstrapped().await;
        let nodes = dht.to_bootstrap().await.len();
        Ok::<_, CoreError>((ok, nodes))
    })
    .await;
    inner.update_report(|r| match result {
        Ok(Ok((true, nodes))) if nodes > 0 => {
            r.dht = CheckState::Ok;
            r.dht_nodes = nodes as u32;
        }
        Ok(Ok((_, nodes))) => {
            r.dht = CheckState::Failed;
            r.dht_nodes = nodes as u32;
        }
        Ok(Err(err)) => {
            r.dht = CheckState::Failed;
            r.dht_nodes = 0;
            r.last_error = Some(err.to_string());
        }
        Err(_) => {
            r.dht = CheckState::Failed;
            r.dht_nodes = 0;
        }
    });
    let report = inner.report.lock().unwrap().clone();
    tracing::info!(estado = ?report.dht, nos = report.dht_nodes, "teste da DHT");
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

fn network(err: impl std::fmt::Display) -> CoreError {
    CoreError::Network(err.to_string())
}
