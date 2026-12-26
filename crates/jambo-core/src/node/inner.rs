//! O estado do nó: o que este PC anuncia, o que sabe dos outros e o que fazer
//! com cada mensagem que chega.

use std::{
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
        Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use distributed_topic_tracker::GossipSender;
use iroh::{protocol::Router, Endpoint, PublicKey, SecretKey};
use iroh_gossip::Gossip;
use tokio::sync::{mpsc, Notify};

use super::CoreEvent;
use crate::{
    channels::{GroupState, Stamp},
    clock,
    config::GOODBYE_MS,
    error::Result,
    flood::{Flood, Verdict},
    media::{self, Media},
    neighbors::Neighbors,
    parts::{self, Inbox, Key, Kind, Outbox, Part},
    presence::{short_id, PresenceBook},
    sounds::GroupSounds,
    store::{KnownMembers, SavedGroup, SavedProfile, Store},
    views::{
        CheckState, GroupView, MemberView, NetReport, NetStatus, OtherGroup, Problem, SignalFrom,
    },
    wire::{self, Abilities, Message, Piece, Presence, Profile, Want},
};

/// Estado local: o que este PC anuncia.
#[derive(Debug, Default)]
pub(super) struct Local {
    pub(super) profile: SavedProfile,
    pub(super) channel: Option<String>,
    pub(super) mic: bool,
    pub(super) cam: bool,
    pub(super) screen: bool,
}

/// Outro PC com a mesma chave que este, percebido pelas mensagens dele.
#[derive(Debug, Default)]
pub(super) struct Twin {
    /// A primeira e a última presença dele, e o número da última.
    heard: Option<(Instant, Instant, u64)>,
}

/// Sem ouvir mais nada por isso, o outro fechou.
const TWIN_GONE: Duration = Duration::from_secs(30);
/// Sobras de antes de o app reabrir chegam de uma vez. Só um PC aberto segue anunciando.
const TWIN_SURE: Duration = Duration::from_secs(10);

impl Twin {
    fn hear(&mut self, now: Instant, seq: u64) {
        match &mut self.heard {
            Some((_, last, number)) if now.saturating_duration_since(*last) < TWIN_GONE => {
                if seq > *number {
                    (*last, *number) = (now, seq);
                }
            }
            heard => *heard = Some((now, now, seq)),
        }
    }

    pub(super) fn is_here(&self, now: Instant) -> bool {
        self.heard.is_some_and(|(first, last, _)| {
            last.saturating_duration_since(first) >= TWIN_SURE
                && now.saturating_duration_since(last) < TWIN_GONE
        })
    }
}

/// Quanto esperar quem chegou dizer se sabe pedir o perfil, antes de mandar sozinho.
const GREET_MS: u64 = 1_500;
/// Quem pede logo depois de o perfil sair ainda vai receber esse.
const JUST_SENT_MS: u64 = 1_000;
/// Um envio serve a todos que pedem nesse tempo.
const PROFILE_EVERY_MS: u64 = 3_000;

/// Quando mandar o próprio nome e a foto sem que tenham mudado. A foto pesa bem mais que o resto
/// e passa pela mesma internet da voz.
#[derive(Debug, Default)]
pub(super) struct ProfileTurn {
    sent_at: Option<u64>,
    wanted: bool,
    /// Quem chegou, e quando já deveria ter dito se sabe pedir.
    arrived: Vec<(String, u64)>,
}

impl ProfileTurn {
    fn sent(&mut self, now: u64) {
        (self.sent_at, self.wanted) = (Some(now), false);
    }

    fn ask(&mut self, now: u64) {
        self.wanted |= self.sent_at.is_none_or(|at| now >= at + JUST_SENT_MS);
    }

    fn greet(&mut self, who: String, now: u64) {
        self.arrived.retain(|(id, _)| *id != who);
        self.arrived.push((who, now + GREET_MS));
        // O que saiu antes não chegou em quem acabou de conectar.
        self.sent_at = None;
    }

    /// É hora de mandar? `can_ask` diz se uma pessoa sabe pedir.
    fn is_due(&mut self, now: u64, can_ask: impl Fn(&str) -> bool) -> bool {
        self.arrived.retain(|(who, until)| {
            let waiting = now < *until;
            self.wanted |= !waiting && !can_ask(who);
            waiting
        });
        self.wanted && self.sent_at.is_none_or(|at| now >= at + PROFILE_EVERY_MS)
    }
}

pub(super) struct Inner {
    pub(super) key: SecretKey,
    pub(super) id: String,
    /// Código do grupo em uso. `None` até a pessoa digitar.
    pub(super) group_code: Mutex<Option<String>>,
    /// Avisa a conexão que o código mudou (entrar no grupo pela primeira vez
    /// ou trocar de grupo).
    pub(super) code_changed: Notify,
    pub(super) store: Store,
    pub(super) local: Mutex<Local>,
    pub(super) book: Mutex<PresenceBook>,
    pub(super) known: Mutex<KnownMembers>,
    pub(super) group: Mutex<GroupState>,
    /// Os outros grupos em que a pessoa já esteve. Eles inteiros ficam só no disco.
    pub(super) others: Mutex<Vec<OtherGroup>>,
    /// O `group.json` existe e ainda não abriu. Até abrir, nada é gravado por
    /// cima dele.
    pub(super) group_unread: AtomicBool,
    /// Os canais mudaram e a gravação falhou: falta tentar de novo.
    pub(super) group_unsaved: AtomicBool,
    /// A pessoa já sabe que o disco não grava. Um aviso por vez que o app abre.
    pub(super) told_not_saving: AtomicBool,
    pub(super) endpoint: Endpoint,
    pub(super) gossip: Gossip,
    /// Por onde mandar pro grupo. `None` enquanto a conexão é refeita.
    pub(super) sender: Mutex<Option<GossipSender>>,
    pub(super) events: mpsc::UnboundedSender<CoreEvent>,
    pub(super) seq: AtomicU64,
    /// Quantos amigos estão conectados direto. Quem conta é o `receive_loop`.
    pub(super) neighbors: AtomicUsize,
    pub(super) report: Mutex<NetReport>,
    /// Recomeça a busca na hora ("tentar de novo"), sem esperar.
    pub(super) wake: Notify,
    /// Pede pra conferir a hora do PC agora.
    pub(super) check_clock: Notify,
    /// Qual teste do servidor de reserva vale. Um novo encerra o de antes.
    pub(super) relay_round: AtomicU64,
    /// O mesmo pro teste da DHT.
    pub(super) dht_round: AtomicU64,
    /// Quando o nó abriu. Base do contador que só anda pra frente.
    pub(super) started: Instant,
    pub(super) closed: AtomicBool,
    pub(super) twin: Mutex<Twin>,
    /// Os sons de entrada e saída do grupo de agora.
    pub(super) sounds: Mutex<GroupSounds>,
    /// Os sons mudaram e a gravação falhou: falta tentar de novo.
    pub(super) sounds_unsaved: AtomicBool,
    /// O que falta mandar e o que está chegando, em pedaços.
    pub(super) outbox: Mutex<Outbox>,
    pub(super) inbox: Mutex<Inbox>,
    pub(super) profile_turn: Mutex<ProfileTurn>,
    /// A versão do app que este PC viu publicada. Zero é nenhuma ainda.
    pub(super) release: AtomicU32,
    /// Quanto cada pessoa ainda pode mandar.
    pub(super) flood: Mutex<Flood>,
    /// Num teste, quantas vezes o perfil saiu.
    #[cfg(test)]
    pub(super) profiles_sent: AtomicUsize,
    pub(super) router: Router,
    pub(super) media: Media,
    /// Num teste, quem acha os outros no lugar da DHT.
    #[cfg(any(test, feature = "lab"))]
    pub(super) lab: Option<crate::lab::Lab>,
}

impl Inner {
    /// Conta pra pessoa que algo falhou neste PC.
    pub(super) fn tell(&self, problem: Problem) {
        let _ = self.events.send(CoreEvent::Problem(problem));
    }

    fn tell_not_saving(&self) {
        if !self.told_not_saving.swap(true, Ordering::Relaxed) {
            self.tell(Problem::NotSaving);
        }
    }

    /// Número de sequência sempre crescente, mesmo depois de reiniciar o app.
    pub(super) fn next_seq(&self) -> u64 {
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
    pub(super) fn stamp(&self) -> Stamp {
        Stamp::new(now_ms(), &self.id)
    }

    /// Anuncia a presença e, se pedido, o perfil. Só depois da tela de
    /// entrada, quando já existe um nome.
    pub(super) async fn announce(&self, with_profile: bool) {
        let messages = {
            let local = self.local.lock().unwrap();
            // Depois da despedida ninguém anuncia mais nada: um anúncio
            // atrasado poria a pessoa de volta no canal.
            if self.is_closed() {
                return;
            }
            let Some(name) = local.profile.name.as_deref() else {
                return;
            };
            let mut messages = vec![self.presence_of(&local)];
            let mark = |bytes: Option<&[u8]>| bytes.map_or(0, parts::mark);
            let banner = local.profile.banner.as_deref().map(str::as_bytes);
            let mut items = vec![
                (wire::ABILITY_BANNER, mark(banner)),
                (wire::ABILITY_MOTION, mark(local.profile.motion.as_deref())),
                (
                    wire::ABILITY_PROFILE,
                    parts::profile_mark(name, local.profile.avatar.as_deref()),
                ),
            ];
            if self.media.shared().is_enabled() {
                items.push((wire::ABILITY_MEDIA, media::VERSION));
            }
            let release = self.release.load(Ordering::Relaxed);
            if release != 0 {
                items.push((wire::ABILITY_RELEASE, release));
            }
            messages.push(Message::Abilities(Abilities {
                seq: self.next_seq(),
                items,
            }));
            if with_profile {
                messages.extend(self.profile_message(&local));
            }
            messages
        };
        for message in &messages {
            self.broadcast(message).await;
        }
    }

    /// O nome e a foto de agora, já contando como mandados.
    fn profile_message(&self, local: &Local) -> Option<Message> {
        let name = local.profile.name.clone()?;
        self.profile_turn.lock().unwrap().sent(self.steady_ms());
        #[cfg(test)]
        self.profiles_sent.fetch_add(1, Ordering::Relaxed);
        Some(Message::Profile(Profile {
            seq: self.next_seq(),
            name,
            avatar: local.profile.avatar.clone(),
        }))
    }

    /// O perfil precisa ir de tempos em tempos, porque alguém não sabe pedir?
    pub(super) fn someone_cannot_ask(&self) -> bool {
        self.book.lock().unwrap().someone_cannot_ask()
    }

    /// O anúncio de presença do estado atual. Pede o estado já travado pra
    /// ordem dos números de sequência ser a das mudanças.
    fn presence_of(&self, local: &Local) -> Message {
        Message::Presence(Presence {
            seq: self.next_seq(),
            channel: local.channel.clone(),
            mic: local.mic,
            cam: local.cam,
            screen: local.screen,
        })
    }

    /// Anuncia que saiu do canal e dá um tempo pra isso sair pela rede. Sem
    /// isso, os amigos veriam a pessoa no canal até o prazo de offline.
    pub(super) async fn say_goodbye(&self, sender: &GossipSender) {
        let message = {
            let mut local = self.local.lock().unwrap();
            if local.profile.name.is_none() {
                return;
            }
            local.channel = None;
            local.cam = false;
            local.screen = false;
            self.presence_of(&local)
        };
        // O gossip não avisa quando a mensagem foi entregue, só quando entrou
        // na fila. Fechar a conexão na hora jogaria a fila fora.
        let deadline = tokio::time::Instant::now() + Duration::from_millis(GOODBYE_MS);
        let _ = tokio::time::timeout_at(deadline, self.send(sender, &message)).await;
        tokio::time::sleep_until(deadline).await;
    }

    /// Manda o nome do grupo e os canais pra quem estiver conectado.
    pub(super) async fn announce_group(&self) {
        let state = self.group.lock().unwrap().clone();
        self.broadcast(&Message::Group(state)).await;
    }

    /// Conta quais são os sons do grupo. Com os do app, que ninguém trocou, não há o que
    /// contar.
    pub(super) async fn announce_sounds(&self) {
        let message = {
            let sounds = self.sounds.lock().unwrap();
            (!sounds.untouched()).then(|| Message::GroupSounds(sounds.tell(self.next_seq())))
        };
        if let Some(message) = message {
            self.broadcast(&message).await;
        }
    }

    /// Mostra e grava os sons do grupo. Falhar em gravar não é erro de quem trocou: o som já
    /// vale, e o [`heartbeat_loop`](super::loops::heartbeat_loop) tenta de novo.
    pub(super) fn sounds_changed(&self) {
        self.emit_sounds();
        self.save_sounds();
    }

    pub(super) fn save_sounds(&self) {
        let saved = on_disk(|| {
            let turn = self.store.turn();
            let mut all = self.store.load_sounds()?;
            let Some(code) = self.group_code.lock().unwrap().clone() else {
                return Ok(());
            };
            all.insert(code, self.sounds.lock().unwrap().clone());
            turn.save_sounds(&all)
        });
        if let Err(err) = &saved {
            tracing::warn!("não consegui salvar os sons do grupo, tento de novo depois: {err}");
            self.tell_not_saving();
        }
        self.sounds_unsaved.store(saved.is_err(), Ordering::Relaxed);
    }

    /// Os sons guardados de um grupo. Sem conseguir ler, os amigos contam de novo.
    pub(super) fn saved_sounds(store: &Store, code: Option<&str>) -> GroupSounds {
        let all = store.load_sounds().unwrap_or_else(|err| {
            tracing::warn!("seguindo com os sons padrão por enquanto: {err}");
            Default::default()
        });
        code.and_then(|code| all.get(code).cloned())
            .unwrap_or_default()
    }

    /// Salva, mostra e espalha uma mudança feita aqui nos canais.
    pub(super) async fn group_changed(&self) {
        self.emit_group();
        self.emit_presence();
        self.announce_group().await;
        self.save_group();
    }

    /// Grava os canais. Falhar aqui não é erro de quem mudou algo: a mudança já
    /// vale e o grupo já sabe. Fica pendente, e o [`heartbeat_loop`] e o
    /// fechamento do app tentam de novo.
    ///
    /// [`heartbeat_loop`]: super::loops::heartbeat_loop
    pub(super) fn save_group(&self) {
        on_disk(|| {
            let turn = self.store.turn();
            let saved = self.read_group_again().and_then(|()| {
                let group = self.group.lock().unwrap().clone();
                turn.save_group(&group)
            });
            if let Err(err) = &saved {
                tracing::warn!("não consegui salvar os canais, tento de novo depois: {err}");
                self.tell_not_saving();
            }
            self.group_unsaved.store(saved.is_err(), Ordering::Relaxed);
        });
        // O `group.json` pode ter aberto só agora, e estragado.
        for problem in self.store.take_problems() {
            self.tell(problem);
        }
    }

    /// Se o `group.json` não abriu quando o app começou, tenta de novo e junta
    /// os canais dele com os de agora.
    fn read_group_again(&self) -> Result<()> {
        if !self.group_unread.load(Ordering::Relaxed) {
            return Ok(());
        }
        let saved = self.store.load_group()?;
        // Sem limite de horário: o que está no disco é deste PC.
        self.group.lock().unwrap().merge(&saved, u64::MAX);
        self.group_unread.store(false, Ordering::Relaxed);
        tracing::info!("o group.json abriu, os canais voltaram");
        self.emit_group();
        self.emit_presence();
        Ok(())
    }

    /// Anota o resultado do teste da hora. Com ela certa, o que foi mudado aqui
    /// com o relógio adiantado volta pro presente.
    pub(super) fn clock_checked(&self, offset_secs: i64) {
        let state = clock::state(offset_secs);
        if state != self.report.lock().unwrap().clock {
            tracing::info!(estado = ?state, segundos = offset_secs, "teste do relógio");
        }
        self.update_report(|r| {
            r.clock = state;
            r.clock_offset_secs = Some(offset_secs.clamp(i32::MIN.into(), i32::MAX.into()) as i32);
        });
        if state == CheckState::Ok {
            self.settle_group();
        }
    }

    /// Uma presença assinada com a minha chave. Acima do último número que saiu daqui, só pode
    /// ser de outro PC.
    fn hear_myself(&self, seq: u64) {
        if seq > self.seq.load(Ordering::Relaxed) {
            self.twin.lock().unwrap().hear(Instant::now(), seq);
        }
    }

    /// Sem resposta dos servidores de hora, vale a de um amigo: o número de
    /// sequência da presença nasce do relógio dele. Dois PCs com a mesma hora
    /// errada é bem mais raro que uma rede que barra o SNTP.
    fn compare_clock(&self, their_seq: u64) {
        if self.report.lock().unwrap().clock != CheckState::Pending {
            return;
        }
        let ahead_ms = now_ms() as i64 - (their_seq / 1000) as i64;
        if clock::state(ahead_ms / 1000) == CheckState::Ok {
            self.settle_group();
        }
    }

    fn settle_group(&self) {
        let changed = {
            let mut group = self.group.lock().unwrap();
            let before = group.clone();
            group.settle(now_ms());
            *group != before
        };
        if changed {
            tracing::info!("mudanças feitas com a hora adiantada voltaram pro presente");
            self.emit_group();
            self.save_group();
        }
        let settled = self.sounds.lock().unwrap().settle(now_ms());
        if settled {
            self.save_sounds();
        }
    }

    pub(super) async fn broadcast(&self, message: &Message) {
        let sender = self.sender.lock().unwrap().clone();
        if let Some(sender) = sender {
            self.send(&sender, message).await;
        }
    }

    async fn send(&self, sender: &GossipSender, message: &Message) {
        match wire::seal(&self.key, message) {
            Ok(bytes) => {
                if let Err(err) = sender.broadcast(bytes).await {
                    tracing::debug!("não consegui enviar ao grupo: {err}");
                }
            }
            Err(err) => tracing::warn!("não consegui montar a mensagem: {err}"),
        }
    }

    /// Trata uma mensagem que chegou do gossip. Os limites de tamanho já foram
    /// conferidos em [`wire::open`].
    ///
    /// `code` é o grupo de onde ela veio. Se a pessoa trocou de grupo, o que
    /// ainda chega do antigo é ignorado; a conferência é feita com a lista já
    /// travada, pra troca não acontecer no meio.
    pub(super) fn on_message(&self, bytes: &[u8], code: &str) {
        let (from, message) = match wire::open(bytes) {
            Ok(opened) => opened,
            Err(err) => {
                tracing::debug!("mensagem descartada: {err}");
                return;
            }
        };
        if self.media.shared().is_cut(from.as_bytes()) {
            return;
        }
        let key = *from.as_bytes();
        let from = from.to_z32();
        if from == self.id {
            if let Message::Presence(presence) = message {
                self.hear_myself(presence.seq);
            }
            return;
        }
        let left = || self.group_code.lock().unwrap().as_deref() != Some(code);
        let now = self.steady_ms();
        let verdict = self.flood.lock().unwrap().hear(key, bytes.len(), now);
        if verdict == Verdict::TooMuch {
            tracing::warn!(de = %short_id(&from), "mensagens demais, ignorando até parar");
        }
        if verdict != Verdict::Fine {
            return;
        }
        match message {
            Message::Presence(presence) => {
                self.compare_clock(presence.seq);
                let changed = {
                    let mut book = self.book.lock().unwrap();
                    !left() && book.apply_presence(&from, presence, now)
                };
                if changed {
                    self.emit_presence();
                }
            }
            Message::Profile(profile) => {
                let changed = {
                    let mut book = self.book.lock().unwrap();
                    !left() && book.apply_profile(&from, profile, now)
                };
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
            Message::Abilities(theirs) => {
                if left() {
                    return;
                }
                self.media
                    .heard_version(&from, theirs.get(wire::ABILITY_MEDIA));
                if let Some(release) = theirs.get(wire::ABILITY_RELEASE) {
                    let new = {
                        let mut book = self.book.lock().unwrap();
                        !left() && book.hear_release(&from, release)
                    };
                    if new {
                        let _ = self.events.send(CoreEvent::Release(release));
                    }
                }
                let banner = theirs.get(wire::ABILITY_BANNER);
                let motion = theirs.get(wire::ABILITY_MOTION);
                let profile = theirs.get(wire::ABILITY_PROFILE);
                let changed = {
                    let mut book = self.book.lock().unwrap();
                    !left()
                        && (book.hear_marks(&from, banner, motion)
                            | book.hear_profile_mark(&from, profile))
                };
                if changed {
                    self.remember(&from);
                    self.emit_presence();
                }
            }
            Message::Piece(piece) => {
                let Some(kind) = Kind::from_number(piece.kind) else {
                    return;
                };
                let mark = piece.mark;
                let part = Part {
                    key: Key { kind, mark },
                    index: piece.index,
                    total: piece.total,
                    bytes: piece.bytes,
                };
                self.hear_part(part, now);
            }
            Message::Want(want) if want.kind == wire::WANT_PROFILE => {
                if want.to == *self.key.public().as_bytes() && !left() {
                    self.profile_turn.lock().unwrap().ask(now);
                }
            }
            Message::Want(want) => {
                let Some(kind) = Kind::from_number(want.kind) else {
                    return;
                };
                let mark = want.mark;
                let key = Key { kind, mark };
                let mine = want.to == *self.key.public().as_bytes();
                if mine && !left() && self.content(key).is_some() {
                    let mut outbox = self.outbox.lock().unwrap();
                    outbox.ask(key, want.first, want.end);
                }
            }
            Message::GroupSounds(theirs) => {
                let changed = {
                    let mut mine = self.sounds.lock().unwrap();
                    !left() && mine.hear(key, &theirs, now_ms())
                };
                if changed {
                    self.sounds_changed();
                }
            }
            Message::Group(theirs) => {
                let (changed, visible) = {
                    let mut mine = self.group.lock().unwrap();
                    if left() {
                        return;
                    }
                    let before = mine.clone();
                    let visible = mine.merge(&theirs, now_ms());
                    (*mine != before, visible)
                };
                if visible {
                    self.emit_group();
                    self.emit_presence();
                }
                // O que não aparece (um canal apagado que este PC nem
                // conhecia) também precisa sobreviver a um reinício.
                if changed {
                    self.save_group();
                }
            }
        }
    }

    /// Junta um pedaço de algo que falta aqui e, com ele inteiro, guarda e mostra.
    fn hear_part(&self, part: Part, now: u64) {
        let key = part.key;
        let wanted = self.book.lock().unwrap().wants(key) || self.sounds.lock().unwrap().wants(key);
        if !wanted {
            return;
        }
        let Some(data) = self.inbox.lock().unwrap().hear(part, now) else {
            return;
        };
        let served = match key.kind {
            Kind::Banner | Kind::Motion => {
                let whose = self.book.lock().unwrap().keep(key, data);
                for id in &whose {
                    self.remember(id);
                }
                if !whose.is_empty() {
                    self.emit_presence();
                }
                !whose.is_empty()
            }
            Kind::Enter | Kind::Leave => {
                let kept = self.sounds.lock().unwrap().keep(key, data);
                if kept {
                    self.sounds_changed();
                }
                kept
            }
        };
        if !served {
            tracing::warn!(tipo = ?key.kind, "chegou inteiro, mas não dá pra usar");
            self.inbox.lock().unwrap().refuse(key);
        }
    }

    /// Um conteúdo que este PC pode mandar.
    fn content(&self, key: Key) -> Option<Vec<u8>> {
        let mine = |bytes: &[u8]| (parts::mark(bytes) == key.mark).then(|| bytes.to_vec());
        match key.kind {
            Kind::Banner => {
                let local = self.local.lock().unwrap();
                local
                    .profile
                    .banner
                    .as_deref()
                    .and_then(|b| mine(b.as_bytes()))
            }
            Kind::Motion => {
                let local = self.local.lock().unwrap();
                local.profile.motion.as_deref().and_then(mine)
            }
            Kind::Enter | Kind::Leave => {
                let sounds = self.sounds.lock().unwrap();
                sounds.data(key).map(|data| data.to_vec())
            }
        }
    }

    /// O perfil, se alguém precisa dele agora, e o pedido do perfil de uma pessoa.
    fn next_profiles(&self, now: u64) -> impl Iterator<Item = Message> {
        // Uma tranca por vez: o `local` vem sempre antes do `profile_turn`.
        let due = {
            let book = self.book.lock().unwrap();
            let mut turn = self.profile_turn.lock().unwrap();
            turn.is_due(now, |who| book.asks_for_profiles(who))
        };
        let mine = due.then(|| self.profile_message(&self.local.lock().unwrap()));
        let ask = self.book.lock().unwrap().next_profile_ask(now);
        let ask = ask.map(|(to, mark)| {
            Message::Want(Want {
                seq: self.next_seq(),
                to,
                kind: wire::WANT_PROFILE,
                mark,
                first: 0,
                end: 1,
            })
        });
        mine.flatten().into_iter().chain(ask)
    }

    /// O que mandar agora: no máximo um pedaço, um perfil e um pedido de cada. Chamado de tempos
    /// em tempos.
    pub(super) fn next_parts(&self) -> Vec<Message> {
        if self.neighbors.load(Ordering::Relaxed) == 0 {
            // Quem pediu saiu, e pede de novo quando voltar.
            self.outbox.lock().unwrap().clear();
            *self.profile_turn.lock().unwrap() = ProfileTurn::default();
            return Vec::new();
        }
        let part = self.outbox.lock().unwrap().next(|key| self.content(key));
        let piece = part.map(|part| {
            Message::Piece(Piece {
                seq: self.next_seq(),
                kind: part.key.kind as u8,
                mark: part.key.mark,
                index: part.index,
                total: part.total,
                bytes: part.bytes,
            })
        });
        let now = self.steady_ms();
        let profiles = self.next_profiles(now);
        let free = self.inbox.lock().unwrap().is_free(now);
        let ask = free.then(|| {
            let mut needs = self.book.lock().unwrap().needs();
            needs.extend(self.sounds.lock().unwrap().needs());
            self.inbox.lock().unwrap().next(&needs, now)
        });
        let want = ask.flatten().map(|ask| {
            Message::Want(Want {
                seq: self.next_seq(),
                to: ask.to,
                kind: ask.key.kind as u8,
                mark: ask.key.mark,
                first: ask.first,
                end: ask.end,
            })
        });
        profiles.chain(piece).chain(want).collect()
    }

    /// Guarda o perfil de um membro, pra mostrar mesmo offline.
    fn remember(&self, id: &str) {
        {
            let mut known = self.known.lock().unwrap();
            let book = self.book.lock().unwrap();
            let Some(member) = book.profile_of(id, now_ms()) else {
                return;
            };
            // Quem a lista esqueceu por falta de vaga também sai do disco.
            known.retain(|id, _| book.contains(id));
            known.insert(id.to_owned(), member);
        }
        let saved = on_disk(|| {
            let turn = self.store.turn();
            let known = self.known.lock().unwrap().clone();
            turn.save_members(&known)
        });
        if let Err(err) = saved {
            tracing::warn!("não consegui salvar os membros: {err}");
            self.tell_not_saving();
        }
    }

    /// Guarda o código do grupo. Trocando de grupo, esquece o antigo: ou tudo
    /// muda, ou nada muda. Devolve se trocou.
    ///
    /// O antigo fica guardado no `groups.json` com os canais e os membros, e um
    /// que já estava lá volta como era. O código vai por último pro disco, com os
    /// canais ainda vazios: se o app morrer no meio, ele abre num dos dois e busca
    /// os canais no `groups.json`; nunca com os canais de um grupo no outro.
    pub(super) fn set_group_code(&self, code: String) -> Result<bool> {
        let turn = self.store.turn();
        let mut profile = self.local.lock().unwrap().profile.clone();
        let old = profile.group_code.replace(code.clone());
        let switched = old.is_some();
        let mut back = None;
        if let Some(old) = old {
            self.read_group_again()?;
            let group = self.group.lock().unwrap().clone();
            let known = self.known.lock().unwrap().clone();
            let mut groups = self.store.load_groups()?;
            groups.retain(|g| g.code != old);
            let old = SavedGroup {
                code: old,
                group: group.clone(),
                members: known.clone(),
            };
            groups.insert(0, old);
            back = groups.iter().find(|g| g.code == code).cloned();
            let others = others(&groups, Some(&code));
            let saved = turn
                .save_groups(&groups)
                .and_then(|()| turn.save_group(&GroupState::default()))
                .and_then(|()| turn.save_members(&KnownMembers::new()))
                .and_then(|()| turn.save_profile(&profile));
            if let Err(err) = saved {
                let undone = [turn.save_group(&group), turn.save_members(&known)];
                for err in undone.into_iter().filter_map(Result::err) {
                    tracing::warn!("não consegui desfazer a troca de grupo: {err}");
                }
                return Err(err);
            }
            *self.others.lock().unwrap() = others;
        } else {
            turn.save_profile(&profile)?;
        }
        let (group, mut known) = back.map(|b| (b.group, b.members)).unwrap_or_default();
        if switched && group != GroupState::default() {
            // Se falhar, o que vale continua no `groups.json`, e o laço tenta de novo.
            let saved = turn
                .save_group(&group)
                .and_then(|()| turn.save_members(&known));
            if let Err(err) = saved {
                tracing::warn!("ainda não gravei os canais do grupo de volta: {err}");
                self.group_unsaved.store(true, Ordering::Relaxed);
            }
        }

        // O código muda antes: daí em diante o que ainda chega do grupo antigo
        // é ignorado.
        let sounds = Self::saved_sounds(&self.store, Some(&code));
        *self.group_code.lock().unwrap() = Some(code);
        *self.sounds.lock().unwrap() = sounds;
        *self.inbox.lock().unwrap() = Inbox::default();
        self.outbox.lock().unwrap().clear();
        let mut local = self.local.lock().unwrap();
        local.profile = profile;
        if switched {
            local.channel = None;
            local.cam = false;
            local.screen = false;
            drop(local);
            let book = PresenceBook::from_known(&known);
            known.retain(|id, _| book.contains(id));
            *self.group.lock().unwrap() = group;
            *self.book.lock().unwrap() = book;
            *self.known.lock().unwrap() = known;
        }
        Ok(switched)
    }

    /// Tira um grupo guardado deste PC, com o código dele.
    pub(super) fn forget_group(&self, code: &str) -> Result<()> {
        let turn = self.store.turn();
        let mut groups = self.store.load_groups()?;
        groups.retain(|g| g.code != code);
        turn.save_groups(&groups)?;
        // Falhando, sobra só um som que ninguém mais usa.
        let forgotten = self.store.load_sounds().and_then(|mut sounds| {
            let had = sounds.remove(code).is_some();
            had.then(|| turn.save_sounds(&sounds)).transpose()
        });
        if let Err(err) = forgotten {
            tracing::warn!("não consegui apagar os sons do grupo tirado: {err}");
        }
        let current = self.local.lock().unwrap().profile.group_code.clone();
        *self.others.lock().unwrap() = others(&groups, current.as_deref());
        Ok(())
    }

    /// Recomeça a busca do grupo do zero, se ninguém estiver conectado. Com
    /// alguém conectado não mexe: derrubaria quem já está conversando.
    pub(super) fn search_again(&self, reason: &str) {
        if self.neighbors.load(Ordering::Relaxed) > 0 {
            return;
        }
        tracing::info!(motivo = reason, "recomeçando a busca do grupo");
        self.wake.notify_one();
    }

    /// Milissegundos desde que o nó abriu: não muda se a hora do PC mudar.
    pub(super) fn steady_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    /// Ids de quem já apareceu antes, pra tentar falar direto.
    pub(super) fn known_peers(&self) -> Vec<PublicKey> {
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
            banner: local.profile.banner.clone(),
            motion: local.profile.motion.clone(),
            online: true,
            is_me: true,
            channel: local.channel.clone(),
            mic: local.mic,
            cam: local.cam,
            screen: local.screen,
        }
    }

    pub(super) fn snapshot(&self) -> Vec<MemberView> {
        let me = self.me();
        self.book.lock().unwrap().snapshot(me)
    }

    pub(super) fn group_view(&self) -> GroupView {
        let group = self.group.lock().unwrap();
        GroupView {
            name: group.name.value.clone(),
            channels: group.views(),
        }
    }

    /// Conta pra mídia quem está no canal: ela liga pra quem entrou e corta quem saiu.
    pub(super) fn follow_presence(&self) {
        self.media.follow(|| self.snapshot());
    }

    pub(super) fn emit_presence(&self) {
        self.follow_presence();
        let _ = self.events.send(CoreEvent::Presence(self.snapshot()));
    }

    pub(super) fn emit_sounds(&self) {
        let view = self.sounds.lock().unwrap().view();
        let _ = self.events.send(CoreEvent::Sounds(view));
    }

    pub(super) fn emit_group(&self) {
        let _ = self.events.send(CoreEvent::Group(self.group_view()));
    }

    /// Muda o diagnóstico e avisa o front. O estado também sai sozinho no
    /// evento `Net`, que a barra de canais usa.
    pub(super) fn update_report(&self, change: impl FnOnce(&mut NetReport)) {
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

    pub(super) fn set_status(&self, status: NetStatus) {
        self.update_report(|r| {
            r.status = status;
            if status != NetStatus::Offline {
                r.retry_in_secs = None;
            }
        });
    }

    /// Guarda quantos vizinhos há e acerta o estado da conexão com isso.
    pub(super) fn set_neighbors(&self, neighbors: &Neighbors) {
        let count = neighbors.len();
        self.neighbors.store(count, Ordering::Relaxed);
        self.set_status(if count > 0 {
            NetStatus::Connected
        } else {
            NetStatus::Searching
        });
    }

    /// Conta tudo pra quem acabou de chegar, que ainda não sabe os canais nem se o nosso perfil
    /// mudou. O perfil só vai a quem pedir, ou sozinho se a pessoa não souber pedir.
    pub(super) async fn greet<'a>(&self, who: impl Iterator<Item = &'a PublicKey>) {
        let now = self.steady_ms();
        for who in who {
            self.profile_turn.lock().unwrap().greet(who.to_z32(), now);
        }
        self.announce(false).await;
        self.announce_group().await;
        self.announce_sounds().await;
    }

    pub(super) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }
}

/// Faz um trabalho de disco, que pode demorar com um antivírus no caminho, sem
/// parar o resto do app.
/// Os grupos guardados, menos o de agora.
pub(super) fn others(groups: &[SavedGroup], current: Option<&str>) -> Vec<OtherGroup> {
    let others = groups.iter().filter(|g| Some(g.code.as_str()) != current);
    let view = |g: &SavedGroup| OtherGroup {
        code: g.code.clone(),
        name: g.group.name.value.clone(),
        channels: g.group.views().into_iter().map(|c| c.name).collect(),
    };
    others.map(view).collect()
}

pub(super) fn on_disk<T>(work: impl FnOnce() -> T) -> T {
    tokio::task::block_in_place(work)
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_outro_pc_aberto_conta_como_a_mesma_identidade() {
        let start = Instant::now();
        let at = |secs| start + Duration::from_secs(secs);
        let mut twin = Twin::default();
        // Sobras de antes de reabrir: chegam juntas, e repetidas mais tarde.
        for (secs, seq) in [(0, 5), (0, 6), (2, 7), (12, 7), (20, 6)] {
            twin.hear(at(secs), seq);
            assert!(!twin.is_here(at(secs)));
        }
        // Outro PC segue anunciando.
        for n in 0..4 {
            twin.hear(at(40 + n * 5), 100 + n);
        }
        assert!(twin.is_here(at(56)));
        assert!(!twin.is_here(at(86)), "fechou");
        twin.hear(at(90), 200);
        assert!(!twin.is_here(at(90)), "começa a contar de novo");
    }

    #[test]
    fn um_envio_serve_a_todos_que_pedem_e_quem_chega_depois_nao_fica_sem() {
        let mut turn = ProfileTurn::default();
        let everyone = |_: &str| true;
        assert!(!turn.is_due(0, everyone));
        // Saiu quando não havia ninguém. Quem conecta em seguida pede, e é atendido na hora.
        turn.sent(10_000);
        turn.greet("bia".into(), 10_200);
        turn.ask(10_500);
        assert!(turn.is_due(10_500, everyone));
        turn.sent(10_500);
        // Quem pede logo depois já vai receber esse; mais tarde, o próximo espera um pouco.
        turn.ask(11_000);
        assert!(!turn.is_due(20_000, everyone));
        turn.sent(20_000);
        turn.ask(21_500);
        assert!(!turn.is_due(22_000, everyone));
        assert!(turn.is_due(23_000, everyone));
        turn.sent(23_000);

        // Pra quem não sabe pedir, vai sozinho, depois de dar tempo de ela dizer que sabe.
        turn.greet("leo".into(), 40_000);
        assert!(!turn.is_due(41_000, |_| false));
        assert!(turn.is_due(41_500, |_| false));
        turn.sent(41_500);
        assert!(!turn.is_due(60_000, |_| false), "uma vez só");
    }
}
