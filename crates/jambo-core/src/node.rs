//! Liga o PC ao grupo.
//!
//! O [`Node`] abre um endpoint do iroh, entra no tópico do grupo pelo gossip e
//! usa a DHT do BitTorrent (via `distributed-topic-tracker`) pra achar os
//! outros PCs só com o código do grupo. Nenhum servidor nosso entra no
//! caminho: a DHT é pública e os servidores de reserva do iroh só repassam
//! pacotes quando a conexão direta não rola.
//!
//! Por cima disso o nó:
//! - anuncia a própria presença a cada [`config::HEARTBEAT_SECS`] segundos;
//! - manda nome e foto de tempos em tempos e quando chega alguém novo;
//! - espalha o nome do grupo, os canais e os sons, e funde o que chega dos outros;
//! - manda aos poucos, pra quem pede, o que é grande: banner, foto que se mexe e sons;
//! - repassa pro front as mensagens do WebRTC endereçadas a este PC;
//! - conta pra [`Media`] quem está no canal, que é com quem ela conversa;
//! - se a conexão com o grupo cair, refaz sozinho, esperando cada vez mais
//!   entre as tentativas (de [`config::RETRY_MIN_SECS`] até
//!   [`config::RETRY_MAX_SECS`]);
//! - enquanto ninguém responde pela DHT, tenta também falar direto com quem
//!   já apareceu antes, pelo id guardado no disco;
//! - testa o servidor de reserva e a DHT, e registra que tipo de rede é esta, pro diagnóstico;
//! - confere a hora do PC, e recomeça a busca se ela for acertada.
//!
//! Tudo o que muda sai como um [`CoreEvent`] no canal devolvido por
//! [`Node::start`].
//!
//! Aqui ficam só as operações que o app chama. O estado e o tratamento das
//! mensagens estão em `inner`, os laços que seguram a conexão em `loops` e os
//! testes do diagnóstico em `checks`.

mod checks;
mod inner;
mod loops;
mod surroundings;
#[cfg(test)]
mod tests;

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use iroh::{endpoint::presets, protocol::Router, Endpoint, PublicKey, SecretKey};
use iroh_gossip::Gossip;
use tokio::sync::{mpsc, Notify};

use self::{
    checks::{check_dht, check_relay, clock_loop},
    inner::{on_disk, others, Inner, Local},
    loops::{connect_loop, heartbeat_loop, parts_loop},
    surroundings::watch_surroundings,
};
use crate::{
    blob::Blob,
    channels::GroupState,
    config::{
        self, CLOSE_MS, MAX_AVATAR_BYTES, MAX_BANNER_BYTES, MAX_GOSSIP_MESSAGE_BYTES,
        MAX_SIGNAL_BYTES,
    },
    error::{CoreError, Result},
    identity,
    media::{self, Media, Timing},
    motion, names,
    presence::{short_id, PresenceBook},
    sounds::{self, SoundsView, Which},
    store::{SavedProfile, Store},
    views::{
        CheckState, GroupView, MemberView, NetReport, NetStatus, Problem, ProfileView, SignalFrom,
    },
    wire::{Message, Signal},
};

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
    /// Os sons de entrada e saída do grupo mudaram, ou um deles chegou.
    Sounds(SoundsView),
    /// Alguém do grupo diz que essa versão do app saiu ([`Node::tell_release`]). É só uma dica:
    /// quem decide é o que está publicado.
    Release(u32),
    /// Algo falhou neste PC e a pessoa precisa saber.
    Problem(Problem),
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
        // O que pode dar erro no disco vem antes de abrir a rede.
        let (key, broken_key) = identity::load_or_create(&cfg.data_dir)?;
        let store = Store::new(&cfg.data_dir);
        let profile = store.load_profile()?;
        let endpoint = Endpoint::builder(presets::N0)
            .transport_config(media::transport_config())
            .secret_key(key.clone())
            .bind()
            .await
            .map_err(network)?;
        let group_code = cfg.group_code.or_else(|| profile.group_code.clone());
        let (node, rx) = Node::open(
            store,
            profile,
            group_code,
            key,
            endpoint,
            Some(media::side_opener()),
            #[cfg(any(test, feature = "lab"))]
            None,
        );

        let inner = &node.inner;
        if broken_key {
            inner.tell(Problem::IdentityReset);
        }
        tokio::spawn(connect_loop(inner.clone()));
        tokio::spawn(heartbeat_loop(inner.clone()));
        tokio::spawn(parts_loop(Arc::downgrade(inner)));
        tokio::spawn(check_relay(inner.clone()));
        tokio::spawn(check_dht(inner.clone()));
        tokio::spawn(clock_loop(inner.clone()));
        tokio::spawn(watch_surroundings(inner.clone()));

        tracing::info!(id = %short_id(&inner.id), "nó iniciado");
        Ok((node, rx))
    }

    /// O mesmo que [`start`](Self::start), num endpoint que já abriu e sem os testes que usam
    /// a internet.
    #[cfg(any(test, feature = "lab"))]
    pub(crate) fn start_in_lab(
        cfg: NodeConfig,
        key: SecretKey,
        broken_key: bool,
        endpoint: Endpoint,
        lab: crate::lab::Lab,
    ) -> Result<(Node, mpsc::UnboundedReceiver<CoreEvent>)> {
        let store = Store::new(&cfg.data_dir);
        let profile = store.load_profile()?;
        let code = cfg.group_code.or_else(|| profile.group_code.clone());
        let (node, rx) = Node::open(store, profile, code, key, endpoint, None, Some(lab));
        if broken_key {
            node.inner.tell(Problem::IdentityReset);
        }
        tokio::spawn(connect_loop(node.inner.clone()));
        tokio::spawn(heartbeat_loop(node.inner.clone()));
        tokio::spawn(parts_loop(Arc::downgrade(&node.inner)));
        Ok((node, rx))
    }

    #[cfg(test)]
    pub(crate) fn endpoint(&self) -> &Endpoint {
        &self.inner.endpoint
    }

    /// Monta o nó em cima de um endpoint já aberto, sem começar a procurar
    /// ninguém. Canais e membros que não abrem no disco não impedem o app de
    /// funcionar.
    fn open(
        store: Store,
        profile: SavedProfile,
        group_code: Option<String>,
        key: SecretKey,
        endpoint: Endpoint,
        opener: Option<media::Opener>,
        #[cfg(any(test, feature = "lab"))] lab: Option<crate::lab::Lab>,
    ) -> (Node, mpsc::UnboundedReceiver<CoreEvent>) {
        let (events, rx) = mpsc::unbounded_channel();
        let _ = events.send(CoreEvent::Net(NetStatus::Starting));

        let tell = |problem| events.send(CoreEvent::Problem(problem));
        let mut known = store.load_members();
        let (group, group_unread) = match store.load_group() {
            Ok(group) => (group, false),
            Err(err) => {
                tracing::error!("seguindo só com o Geral por enquanto: {err}");
                let _ = tell(Problem::GroupUnread);
                (GroupState::default(), true)
            }
        };
        let groups = store.load_groups().unwrap_or_else(|err| {
            tracing::error!("seguindo sem a lista de grupos: {err}");
            let _ = tell(Problem::GroupsUnread);
            Vec::new()
        });
        for problem in store.take_problems() {
            let _ = tell(problem);
        }
        // O app fechou no meio de uma troca de grupo: os canais estão na lista.
        let mine = groups.iter().find(|g| Some(&g.code) == group_code.as_ref());
        let group = match mine {
            Some(mine) if !group_unread && group == GroupState::default() => {
                if known.is_empty() {
                    known.clone_from(&mine.members);
                }
                mine.group.clone()
            }
            _ => group,
        };
        let others = others(&groups, group_code.as_deref());
        let sounds = Inner::saved_sounds(&store, group_code.as_deref());
        let book = PresenceBook::from_known(&known);
        known.retain(|id, _| book.contains(id));

        let gossip = Gossip::builder()
            .max_message_size(MAX_GOSSIP_MESSAGE_BYTES)
            .spawn(endpoint.clone());
        let media = Media::new(endpoint.clone(), Timing::default(), opener);
        let router = Router::builder(endpoint.clone())
            .incoming_filter(media.door().filter())
            .accept(iroh_gossip::ALPN, gossip.clone())
            .accept(media::ALPN, media.protocol())
            .spawn();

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
            book: Mutex::new(book),
            known: Mutex::new(known),
            group: Mutex::new(group),
            others: Mutex::new(others),
            group_unread: AtomicBool::new(group_unread),
            group_unsaved: AtomicBool::new(group_unread),
            told_not_saving: AtomicBool::new(false),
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
                surroundings: None,
            }),
            wake: Notify::new(),
            check_clock: Notify::new(),
            relay_round: AtomicU64::new(0),
            dht_round: AtomicU64::new(0),
            started: Instant::now(),
            closed: AtomicBool::new(false),
            twin: Mutex::default(),
            sounds: Mutex::new(sounds),
            sounds_unsaved: AtomicBool::new(false),
            outbox: Mutex::default(),
            inbox: Mutex::default(),
            profile_turn: Mutex::default(),
            release: AtomicU32::new(0),
            flood: Mutex::default(),
            #[cfg(test)]
            profiles_sent: AtomicUsize::new(0),
            router,
            media,
            #[cfg(any(test, feature = "lab"))]
            lab,
        });
        inner.emit_presence();
        inner.emit_group();
        inner.emit_sounds();
        (Node { inner }, rx)
    }

    /// Id deste PC.
    pub fn id(&self) -> &str {
        &self.inner.id
    }

    /// A voz, a câmera e a tela. Começa desligada: veja [`Media::enable`].
    pub fn media(&self) -> &Media {
        &self.inner.media
    }

    /// O próprio perfil.
    pub fn profile(&self) -> ProfileView {
        let local = self.inner.local.lock().unwrap();
        ProfileView {
            id: self.inner.id.clone(),
            name: local.profile.name.clone(),
            avatar: local.profile.avatar.clone(),
            banner: local.profile.banner.clone(),
            motion: local.profile.motion.clone(),
            group_code: local.profile.group_code.clone(),
            groups: self.inner.others.lock().unwrap().clone(),
        }
    }

    /// Salva nome e foto e avisa o grupo. O banner fica como está, e a foto que se mexe também,
    /// se a foto é a mesma.
    pub async fn save_profile(&self, name: String, avatar: Option<String>) -> Result<ProfileView> {
        let now = self.profile();
        let motion = now.motion.filter(|_| now.avatar == avatar);
        self.save_whole_profile(name, avatar, now.banner, motion)
            .await
    }

    /// Salva o perfil inteiro e avisa o grupo. `motion` são os quadros da foto
    /// ([`crate::motion::pack`]), se ela se mexe.
    pub async fn save_whole_profile(
        &self,
        name: String,
        avatar: Option<String>,
        banner: Option<String>,
        motion: Option<Blob>,
    ) -> Result<ProfileView> {
        let name = names::check(&name)?;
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
        if let Some(b) = &banner {
            if b.len() > MAX_BANNER_BYTES {
                return Err(CoreError::BannerTooBig {
                    max: MAX_BANNER_BYTES / 1024,
                });
            }
            if !config::is_valid_banner(b) {
                return Err(CoreError::InvalidBanner);
            }
        }
        if motion.as_deref().is_some_and(|m| !motion::is_valid(m)) {
            return Err(CoreError::InvalidMotion);
        }
        // Sem a foto parada, não há o que mexer.
        let motion = motion.filter(|_| avatar.is_some());
        on_disk(|| {
            let turn = self.inner.store.turn();
            let profile = SavedProfile {
                name: Some(name),
                avatar,
                banner,
                motion,
                group_code: self.profile().group_code,
            };
            turn.save_profile(&profile)?;
            self.inner.local.lock().unwrap().profile = profile;
            Ok::<_, CoreError>(())
        })?;
        self.inner.announce(true).await;
        self.inner.emit_presence();
        Ok(self.profile())
    }

    /// Guarda o código do grupo e entra nele. Trocar de código troca de grupo:
    /// o antigo fica guardado neste PC, e voltar pra ele traz de volta canais e membros.
    /// Digitar o mesmo código recomeça a busca. Com erro, nada muda: continua no
    /// grupo em que estava.
    pub async fn set_group_code(&self, code: String) -> Result<ProfileView> {
        let code = config::clean_group_code(&code)?;
        if self.profile().group_code.as_ref() == Some(&code) {
            self.inner.search_again("mesmo código digitado de novo");
            return Ok(self.profile());
        }
        let switched = on_disk(|| self.inner.set_group_code(code))?;
        self.inner.code_changed.notify_one();
        tracing::info!(trocou = switched, "código do grupo definido");
        self.inner.emit_group();
        self.inner.emit_sounds();
        self.inner.emit_presence();
        Ok(self.profile())
    }

    /// Tira um dos outros grupos da lista deste PC. Não muda nada pros amigos.
    pub async fn forget_group(&self, code: String) -> Result<ProfileView> {
        on_disk(|| self.inner.forget_group(&code))?;
        Ok(self.profile())
    }

    /// Entra num canal de voz, pelo id.
    pub async fn join_channel(&self, channel: String) -> Result<()> {
        if !self.inner.group.lock().unwrap().is_live(&channel) {
            return Err(CoreError::UnknownChannel(channel));
        }
        self.inner.local.lock().unwrap().channel = Some(channel);
        self.inner.follow_presence();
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
        // Antes do anúncio, que espera a rede.
        self.inner.follow_presence();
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

    /// Conta pro grupo, agora e daqui em diante, que essa versão do app está publicada.
    pub async fn tell_release(&self, release: u32) {
        self.inner.release.store(release, Ordering::Relaxed);
        self.inner.announce(false).await;
    }

    /// Manda uma mensagem do WebRTC pra um membro.
    pub async fn send_signal(&self, to: &str, payload: String) -> Result<()> {
        let to = PublicKey::from_z32(to).map_err(|_| CoreError::BadMemberId)?;
        if payload.len() > MAX_SIGNAL_BYTES {
            return Err(CoreError::OutOfLimits("sinalização"));
        }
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
        self.inner.group_changed().await;
        Ok(id)
    }

    /// Troca o nome de um canal.
    pub async fn rename_channel(&self, id: String, name: String) -> Result<()> {
        let stamp = self.inner.stamp();
        self.inner.group.lock().unwrap().rename(&id, &name, stamp)?;
        self.inner.group_changed().await;
        Ok(())
    }

    /// Apaga um canal. Quem estava nele (inclusive você) sai.
    pub async fn delete_channel(&self, id: String) -> Result<()> {
        let stamp = self.inner.stamp();
        self.inner.group.lock().unwrap().delete(&id, stamp)?;
        let was_inside = self.inner.local.lock().unwrap().channel.as_deref() == Some(id.as_str());
        if was_inside {
            self.leave_channel().await;
        }
        self.inner.group_changed().await;
        Ok(())
    }

    /// Troca o nome do grupo.
    pub async fn rename_group(&self, name: String) -> Result<()> {
        let stamp = self.inner.stamp();
        self.inner
            .group
            .lock()
            .unwrap()
            .rename_group(&name, stamp)?;
        self.inner.group_changed().await;
        Ok(())
    }

    /// Os sons de entrada e saída do grupo.
    pub fn sounds(&self) -> SoundsView {
        self.inner.sounds.lock().unwrap().view()
    }

    /// Troca um dos sons do grupo, pra todos. `data` vem de [`crate::sounds::pack`]; sem ele,
    /// volta o som do app.
    pub async fn set_group_sound(&self, which: Which, data: Option<Blob>) -> Result<()> {
        let bad = |data: &Blob| sounds::packets(data).is_none();
        if data.as_ref().is_some_and(bad) {
            let max = sounds::MAX_SECS;
            return Err(CoreError::InvalidSound { max });
        }
        let stamp = self.inner.stamp();
        self.inner.sounds.lock().unwrap().set(which, data, stamp);
        self.inner.sounds_changed();
        self.inner.announce_sounds().await;
        Ok(())
    }

    /// A identidade deste PC está em uso em outro PC agora. Volta a `false` 30 s depois de o
    /// outro fechar.
    ///
    /// É pra perguntar de tempos em tempos. Só vira `true` depois de 10 s ouvindo o outro, pra
    /// não confundir com o próprio app reabrindo ou trocando de rede. Nem sempre dá pra
    /// perceber: quem conta são os amigos, e um amigo só não repassa pra mim o que veio de
    /// alguém com o meu id. Com um amigo no canal, quem avisa é
    /// [`LinkFailure::OpenElsewhere`](crate::media::LinkFailure::OpenElsewhere).
    pub fn is_open_elsewhere(&self) -> bool {
        self.inner.twin.lock().unwrap().is_here(Instant::now())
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
        #[cfg(any(test, feature = "lab"))]
        if self.inner.lab.is_some() {
            self.inner.search_again("pedido da pessoa");
            return;
        }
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

    /// Avisa o grupo que saiu do canal, grava o que ficou pendente e fecha as
    /// conexões. Chamado quando o app fecha. Demora no máximo
    /// [`config::GOODBYE_MS`] mais [`CLOSE_MS`], com a rede como estiver. Chamar
    /// de novo não faz nada.
    pub async fn shutdown(&self) {
        // Pega o caminho de saída antes de marcar como fechado: daí em diante
        // os laços começam a largar o grupo. Sem ninguém conectado não há a
        // quem avisar.
        let sender = self.inner.sender.lock().unwrap().clone();
        let sender = sender.filter(|_| self.inner.neighbors.load(Ordering::Relaxed) > 0);
        if self.inner.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        self.inner.media.close();
        if let Some(sender) = sender {
            self.inner.say_goodbye(&sender).await;
        }
        self.inner.wake.notify_one();
        // Numa thread à parte: o disco preso não pode segurar o fechamento.
        let last_save = async {
            if self.inner.group_unsaved.load(Ordering::Relaxed) {
                let inner = self.inner.clone();
                let _ = tokio::task::spawn_blocking(move || inner.save_group()).await;
            }
        };
        let close = async { tokio::join!(self.inner.router.shutdown(), last_save).0 };
        match tokio::time::timeout(Duration::from_millis(CLOSE_MS), close).await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => tracing::warn!("erro ao fechar a rede: {err}"),
            Err(_) => tracing::warn!("demorou demais pra fechar, saindo assim mesmo"),
        }
    }
}

fn network(err: impl std::fmt::Display) -> CoreError {
    CoreError::Network(err.to_string())
}
