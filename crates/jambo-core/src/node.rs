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
//! - repassa pro front as mensagens do WebRTC endereçadas a este PC.
//!
//! Tudo o que muda sai como um [`CoreEvent`] no canal devolvido por
//! [`Node::start`].

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use distributed_topic_tracker::{
    AutoDiscoveryGossip, Config, GossipReceiver, GossipSender, RecordPublisher, Topic, TopicId,
};
use iroh::{endpoint::presets, protocol::Router, Endpoint, PublicKey, SecretKey};
use iroh_gossip::{Event, Gossip};
use tokio::sync::mpsc;

use crate::{
    config::{
        self, HEARTBEAT_SECS, MAX_AVATAR_BYTES, MAX_GOSSIP_MESSAGE_BYTES,
        PROFILE_EVERY_N_HEARTBEATS,
    },
    error::{CoreError, Result},
    identity,
    presence::PresenceBook,
    store::{KnownMember, KnownMembers, SavedProfile, Store},
    views::{MemberView, NetStatus, ProfileView, SignalFrom},
    wire::{self, Message, Presence, Profile, Signal},
};

/// O que o nó precisa pra começar.
#[derive(Debug, Clone)]
pub struct NodeConfig {
    /// Pasta onde ficam a chave, o perfil e os membros conhecidos.
    pub data_dir: PathBuf,
    /// Segredo do grupo. Quem tem o mesmo código se encontra.
    pub group_code: String,
}

impl NodeConfig {
    /// Usa o código do grupo embutido no build.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            group_code: config::group_code().to_owned(),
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
    store: Store,
    local: Mutex<Local>,
    book: Mutex<PresenceBook>,
    known: Mutex<KnownMembers>,
    sender: GossipSender,
    events: mpsc::UnboundedSender<CoreEvent>,
    seq: AtomicU64,
    neighbors: AtomicUsize,
    status: Mutex<NetStatus>,
    router: Router,
    _topic: Topic,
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

        let signing_key = ed25519_dalek::SigningKey::from_bytes(&key.to_bytes());
        let publisher = RecordPublisher::new(
            TopicId::new(config::topic_name(&cfg.group_code)),
            signing_key,
            None,
            cfg.group_code.as_bytes().to_vec(),
            Config::default(),
        );
        let topic = gossip
            .subscribe_and_join_with_auto_discovery_no_wait(publisher)
            .await
            .map_err(network)?;
        let (sender, receiver) = topic.split().await.map_err(network)?;

        let inner = Arc::new(Inner {
            id: key.public().to_z32(),
            key,
            store,
            local: Mutex::new(Local {
                profile,
                mic: true,
                ..Local::default()
            }),
            book: Mutex::new(PresenceBook::from_known(&known)),
            known: Mutex::new(known),
            sender,
            events,
            seq: AtomicU64::new(0),
            neighbors: AtomicUsize::new(0),
            status: Mutex::new(NetStatus::Starting),
            router,
            _topic: topic,
        });
        inner.set_status(NetStatus::Searching);
        inner.emit_presence();

        tokio::spawn(receive_loop(inner.clone(), receiver));
        tokio::spawn(heartbeat_loop(inner.clone()));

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
        }
    }

    /// Salva nome e foto e avisa o grupo.
    pub async fn save_profile(&self, name: String, avatar: Option<String>) -> Result<ProfileView> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(CoreError::EmptyName);
        }
        if avatar.as_ref().is_some_and(|a| a.len() > MAX_AVATAR_BYTES) {
            return Err(CoreError::AvatarTooBig {
                max: MAX_AVATAR_BYTES / 1024,
            });
        }
        let profile = SavedProfile {
            name: Some(name),
            avatar,
        };
        self.inner.store.save_profile(&profile)?;
        self.inner.local.lock().unwrap().profile = profile;
        self.inner.announce(true).await;
        self.inner.emit_presence();
        Ok(self.profile())
    }

    /// Entra num canal de voz.
    pub async fn join_channel(&self, channel: String) -> Result<()> {
        if !config::is_channel(&channel) {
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

    /// A lista atual de membros.
    pub fn members(&self) -> Vec<MemberView> {
        self.inner.snapshot()
    }

    /// O estado atual da conexão.
    pub fn status(&self) -> NetStatus {
        *self.inner.status.lock().unwrap()
    }

    /// Fecha as conexões. Chamado quando o app fecha.
    pub async fn shutdown(&self) {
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

    async fn broadcast(&self, message: &Message) {
        match wire::seal(&self.key, message) {
            Ok(bytes) => {
                if let Err(err) = self.sender.broadcast(bytes).await {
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
        let now = now_ms();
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
                    .is_some_and(|a| a.len() > MAX_AVATAR_BYTES)
                {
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
        }
    }

    /// Guarda nome e foto de um membro, pra mostrar mesmo offline.
    fn remember(&self, id: &str) {
        let Some((name, avatar, last_seen_ms)) = self.book.lock().unwrap().profile_of(id) else {
            return;
        };
        let mut known = self.known.lock().unwrap();
        known.insert(
            id.to_owned(),
            KnownMember {
                name,
                avatar,
                last_seen_ms,
            },
        );
        if let Err(err) = self.store.save_members(&known) {
            tracing::warn!("não consegui salvar os membros: {err}");
        }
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

    fn emit_presence(&self) {
        let _ = self.events.send(CoreEvent::Presence(self.snapshot()));
    }

    fn set_status(&self, status: NetStatus) {
        let mut current = self.status.lock().unwrap();
        if *current != status {
            *current = status;
            let _ = self.events.send(CoreEvent::Net(status));
        }
    }
}

async fn receive_loop(inner: Arc<Inner>, mut receiver: GossipReceiver) {
    loop {
        match receiver.next().await {
            Ok(Event::Received(message)) => inner.on_message(&message.content),
            Ok(Event::NeighborUp(_)) => {
                inner.neighbors.fetch_add(1, Ordering::Relaxed);
                inner.set_status(NetStatus::Connected);
                // Quem acabou de chegar ainda não sabe nosso nome.
                inner.announce(true).await;
            }
            Ok(Event::NeighborDown(_)) => {
                let before = inner.neighbors.fetch_sub(1, Ordering::Relaxed);
                if before <= 1 {
                    inner.neighbors.store(0, Ordering::Relaxed);
                    inner.set_status(NetStatus::Searching);
                }
            }
            Ok(Event::Lagged) => tracing::debug!("algumas mensagens do gossip se perderam"),
            Ok(_) => {}
            Err(err) => {
                tracing::warn!("o gossip parou: {err}");
                inner.set_status(NetStatus::Searching);
                break;
            }
        }
    }
}

async fn heartbeat_loop(inner: Arc<Inner>) {
    let mut ticker = tokio::time::interval(Duration::from_secs(HEARTBEAT_SECS));
    let mut tick: u64 = 0;
    loop {
        ticker.tick().await;
        if Arc::strong_count(&inner) == 1 {
            break;
        }
        tick += 1;
        inner.announce(tick % PROFILE_EVERY_N_HEARTBEATS == 1).await;
        let expired = inner.book.lock().unwrap().expire(now_ms());
        if expired {
            inner.emit_presence();
        }
    }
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
