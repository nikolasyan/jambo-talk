//! Quem está online e onde.
//!
//! Lógica pura, sem rede: recebe as mensagens já abertas e o horário, e
//! responde se algo mudou. Assim dá pra testar tudo sem abrir conexão.
//!
//! O horário é de um contador que só anda pra frente (milissegundos desde que
//! o app abriu), não o do Windows: acertar o relógio do PC com o app aberto
//! não pode derrubar nem congelar a lista.

use std::collections::BTreeMap;

use iroh::PublicKey;

use crate::{
    blob::Blob,
    config::{self, MAX_MEMBERS, OFFLINE_AFTER_SECS},
    motion, names,
    parts::{self, Key, Kind, Need},
    store::{KnownMember, KnownMembers},
    views::MemberView,
    wire::{Presence, Profile},
};

/// Quanto esperar por um perfil que já pode estar a caminho, antes de pedir.
const PROFILE_GRACE_MS: u64 = 500;

/// Quanto esperar pra pedir de novo pela primeira vez: o pedido pode ter se perdido.
const PROFILE_SOON_MS: u64 = 3_000;

/// Quanto esperar daí em diante. Aumenta a cada pedido sem resposta.
const PROFILE_AGAIN_MS: u64 = 10_000;

/// Quantas vezes [`PROFILE_AGAIN_MS`], no máximo.
const MAX_PROFILE_WAITS: u64 = 30;

#[derive(Debug, Clone, Default)]
struct Entry {
    name: Option<String>,
    avatar: Option<String>,
    banner: Option<String>,
    banner_marks: Marks,
    motion: Option<Blob>,
    motion_marks: Marks,
    /// Do nome e da foto. Sem marca anunciada, o app dela é antigo.
    profile_marks: Marks,
    /// Desde quando falta o perfil ou, já pedido, quando foi; e quantas vezes foi pedido.
    profile_asked: Option<(u64, u64)>,
    /// O perfil já foi conferido desde que a pessoa chegou.
    noted: bool,
    /// A versão do app que ela diz que saiu.
    release: u32,
    presence: Option<Presence>,
    presence_seq: u64,
    profile_seq: u64,
    heard_at_ms: u64,
    /// Quando foi visto nas outras vezes que o app abriu, pelo relógio do PC.
    last_seen_ms: u64,
    online: bool,
}

/// As marcas de algo que vem em pedaços. Zero é não ter.
#[derive(Debug, Clone, Copy, Default)]
struct Marks {
    /// A do que está guardado aqui.
    held: u32,
    /// A que a pessoa anunciou.
    told: u32,
}

impl Marks {
    fn of(bytes: Option<&[u8]>) -> Self {
        let mark = bytes.map_or(0, parts::mark);
        Self {
            held: mark,
            told: mark,
        }
    }

    fn missing(self) -> bool {
        self.told != 0 && self.told != self.held
    }
}

impl Entry {
    fn marks(&self, kind: Kind) -> Option<Marks> {
        match kind {
            Kind::Banner => Some(self.banner_marks),
            Kind::Motion => Some(self.motion_marks),
            Kind::Enter | Kind::Leave => None,
        }
    }

    /// Quem chega agora ainda não anunciou nada, e pode ter trocado de versão.
    fn start_over(&mut self) {
        self.profile_seq = 0;
        self.noted = false;
        self.profile_marks.told = 0;
        self.profile_asked = None;
    }

    /// A animação guardada, se ainda é a da foto de agora.
    fn live_motion(&self) -> Option<Blob> {
        let Marks { held, told } = self.motion_marks;
        self.motion.clone().filter(|_| held == told)
    }
}

/// O que o PC sabe sobre os outros membros. Guarda no máximo [`MAX_MEMBERS`]:
/// pra entrar mais um, sai quem está offline há mais tempo. Quem está online
/// nunca sai; se todos estiverem, quem chegou por último espera uma vaga.
#[derive(Debug, Default)]
pub struct PresenceBook {
    entries: BTreeMap<String, Entry>,
}

impl PresenceBook {
    /// Começa com os membros já conhecidos, todos offline.
    pub fn from_known(known: &KnownMembers) -> Self {
        let entries = known
            .iter()
            .map(|(id, m)| {
                let banner = m.banner.clone().filter(|b| config::is_valid_banner(b));
                let motion = m.motion.clone().filter(|m| motion::is_valid(m));
                let name = names::fit(&m.name);
                // Pode ser de uma versão que conferia menos.
                let avatar = m.avatar.clone().filter(|a| config::is_valid_avatar(a));
                let entry = Entry {
                    profile_marks: Marks {
                        held: parts::profile_mark(&name, avatar.as_deref()),
                        told: 0,
                    },
                    banner_marks: Marks::of(banner.as_deref().map(str::as_bytes)),
                    banner,
                    motion_marks: Marks::of(motion.as_deref()),
                    motion,
                    name: Some(name),
                    avatar,
                    last_seen_ms: m.last_seen_ms,
                    ..Entry::default()
                };
                (id.clone(), entry)
            })
            .collect();
        let mut book = Self { entries };
        while book.entries.len() > MAX_MEMBERS {
            book.forget_oldest();
        }
        book
    }

    /// Se a pessoa está na lista.
    pub fn contains(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    /// Esquece quem está offline há mais tempo. Devolve `false` se não há
    /// ninguém offline.
    fn forget_oldest(&mut self) -> bool {
        let oldest = self
            .entries
            .iter()
            .filter(|(_, e)| !e.online)
            .min_by_key(|(_, e)| (e.heard_at_ms, e.last_seen_ms))
            .map(|(id, _)| id.clone());
        oldest.is_some_and(|id| self.entries.remove(&id).is_some())
    }

    /// A ficha de uma pessoa, criando se precisar. `None` se não há vaga.
    fn entry(&mut self, id: &str) -> Option<&mut Entry> {
        if !self.contains(id) && self.entries.len() >= MAX_MEMBERS && !self.forget_oldest() {
            return None;
        }
        Some(self.entries.entry(id.to_owned()).or_default())
    }

    /// Aplica um anúncio de presença. Devolve `true` se algo visível mudou.
    pub fn apply_presence(&mut self, id: &str, presence: Presence, now_ms: u64) -> bool {
        let Some(entry) = self.entry(id) else {
            return false;
        };
        if presence.seq <= entry.presence_seq {
            return false;
        }
        if !entry.online {
            // Chegou agora: um perfil que veio antes (atrasado, de outra vez
            // que o app estava aberto) não pode barrar os novos.
            entry.start_over();
        }
        let changed = !entry.online || entry.presence.as_ref() != Some(&presence_state(&presence));
        entry.presence_seq = presence.seq;
        entry.presence = Some(presence_state(&presence));
        entry.heard_at_ms = now_ms;
        entry.online = true;
        changed
    }

    /// Aplica nome e foto. Não põe ninguém online: quem diz isso é a presença,
    /// que vai logo antes do perfil e traz o canal junto. Devolve `true` se algo
    /// visível mudou ou se é o primeiro perfil desde que a pessoa chegou, pra
    /// anotar quando ela foi vista.
    pub fn apply_profile(&mut self, id: &str, profile: Profile, now_ms: u64) -> bool {
        let Some(entry) = self.entry(id) else {
            return false;
        };
        if profile.seq <= entry.profile_seq {
            return false;
        }
        let changed = !std::mem::replace(&mut entry.noted, true)
            || entry.name.as_deref() != Some(profile.name.as_str())
            || entry.avatar != profile.avatar;
        entry.profile_seq = profile.seq;
        entry.profile_marks.held = parts::profile_mark(&profile.name, profile.avatar.as_deref());
        entry.name = Some(profile.name);
        entry.avatar = profile.avatar;
        entry.heard_at_ms = now_ms;
        changed
    }

    /// Anota a marca do banner e a da foto que se mexe. `None` é um app que não tem isso.
    /// Devolve `true` se algo visível mudou.
    pub fn hear_marks(&mut self, id: &str, banner: Option<u32>, motion: Option<u32>) -> bool {
        let Some(entry) = self.entries.get_mut(id) else {
            return false;
        };
        let mut changed = false;
        if let Some(mark) = banner {
            entry.banner_marks.told = mark;
            if mark == 0 {
                changed |= entry.banner.take().is_some();
                entry.banner_marks.held = 0;
            }
        }
        if let Some(mark) = motion {
            let before = entry.live_motion().is_some();
            entry.motion_marks.told = mark;
            if mark == 0 {
                entry.motion = None;
                entry.motion_marks.held = 0;
            }
            changed |= before != entry.live_motion().is_some();
        }
        changed
    }

    /// Anota a marca do nome e da foto. `None` é um app que não tem isso. Como no
    /// [`apply_profile`](Self::apply_profile), devolve `true` na primeira vez que o perfil
    /// guardado confere desde que a pessoa chegou.
    pub fn hear_profile_mark(&mut self, id: &str, mark: Option<u32>) -> bool {
        let Some(entry) = self.entries.get_mut(id) else {
            return false;
        };
        let told = mark.unwrap_or(0);
        if entry.profile_marks.told != told {
            entry.profile_asked = None;
        }
        entry.profile_marks.told = told;
        let checked = told != 0 && !entry.profile_marks.missing();
        checked && entry.online && !std::mem::replace(&mut entry.noted, true)
    }

    /// Anota a versão do app que essa pessoa diz que saiu. Devolve `true` se é outra: cada um
    /// repete a sua a cada poucos segundos.
    pub fn hear_release(&mut self, id: &str, release: u32) -> bool {
        let entry = self.entries.get_mut(id);
        entry.is_some_and(|entry| std::mem::replace(&mut entry.release, release) != release)
    }

    /// Essa pessoa sabe pedir o perfil que falta?
    pub fn asks_for_profiles(&self, id: &str) -> bool {
        let entry = self.entries.get(id);
        entry.is_some_and(|entry| entry.profile_marks.told != 0)
    }

    /// Há alguém online que não sabe pedir o perfil? Pra essa pessoa ele precisa ir sozinho.
    pub fn someone_cannot_ask(&self) -> bool {
        let mut online = self.entries.values().filter(|entry| entry.online);
        online.any(|entry| entry.profile_marks.told == 0)
    }

    /// De quem pedir o perfil agora, e a marca dele. Um por vez, pra quem chega num grupo cheio
    /// não receber todas as fotos juntas.
    pub fn next_profile_ask(&mut self, now_ms: u64) -> Option<([u8; 32], u32)> {
        let mut best: Option<(&String, &mut Entry)> = None;
        for (id, entry) in &mut self.entries {
            if !entry.online || !entry.profile_marks.missing() {
                entry.profile_asked = None;
                continue;
            }
            let (at, times) = *entry.profile_asked.get_or_insert((now_ms, 0));
            let wait = match times {
                0 => PROFILE_GRACE_MS,
                1 => PROFILE_SOON_MS,
                n => PROFILE_AGAIN_MS * (n - 1).min(MAX_PROFILE_WAITS),
            };
            let order = |entry: &Entry| entry.profile_asked.map(|(at, times)| (times, at));
            let first = best.as_ref().is_none_or(|(_, b)| order(entry) < order(b));
            if now_ms >= at + wait && first {
                best = Some((id, entry));
            }
        }
        let (id, entry) = best?;
        let times = entry.profile_asked.map_or(0, |(_, times)| times);
        entry.profile_asked = Some((now_ms, times + 1));
        let to = PublicKey::from_z32(id).ok()?;
        Some((*to.as_bytes(), entry.profile_marks.told))
    }

    /// O que falta de quem está online, e quem tem.
    pub fn needs(&self) -> Vec<Need> {
        let mut out: Vec<Need> = Vec::new();
        for (id, entry) in self.entries.iter().filter(|(_, e)| e.online) {
            for kind in [Kind::Banner, Kind::Motion] {
                let Some(marks) = entry.marks(kind).filter(|marks| marks.missing()) else {
                    continue;
                };
                let Ok(holder) = PublicKey::from_z32(id) else {
                    continue;
                };
                let mark = marks.told;
                let key = Key { kind, mark };
                let holder = *holder.as_bytes();
                match out.iter_mut().find(|need| need.key == key) {
                    Some(need) => need.holders.push(holder),
                    None => out.push(Need {
                        key,
                        holders: vec![holder],
                    }),
                }
            }
        }
        out
    }

    /// Falta isto pra alguém da lista?
    pub fn wants(&self, key: Key) -> bool {
        self.entries.values().any(|entry| {
            let marks = entry.marks(key.kind);
            marks.is_some_and(|marks| marks.missing() && marks.told == key.mark)
        })
    }

    /// Guarda o que chegou inteiro, em todos que anunciaram a mesma marca. Devolve de quem é:
    /// ninguém, se não prestou.
    pub fn keep(&mut self, key: Key, data: Vec<u8>) -> Vec<String> {
        let (mut image, mut frames) = (None, None);
        match key.kind {
            Kind::Banner => {
                let text = String::from_utf8(data).ok();
                image = text.filter(|text| config::is_valid_banner(text));
            }
            Kind::Motion if motion::is_valid(&data) => frames = Some(Blob::from(data)),
            _ => {}
        }
        if image.is_none() && frames.is_none() {
            return Vec::new();
        }
        let mut whose = Vec::new();
        for (id, entry) in &mut self.entries {
            let marks = match key.kind {
                Kind::Banner => &mut entry.banner_marks,
                _ => &mut entry.motion_marks,
            };
            if marks.told != key.mark || !marks.missing() {
                continue;
            }
            marks.held = key.mark;
            match key.kind {
                Kind::Banner => entry.banner.clone_from(&image),
                _ => entry.motion.clone_from(&frames),
            }
            whose.push(id.clone());
        }
        whose
    }

    /// Marca como offline quem sumiu. Devolve `true` se alguém saiu.
    ///
    /// A contagem de sequência de quem saiu recomeça. Ela nasce da hora do PC
    /// da pessoa: quem estava com o relógio adiantado, acertou e reabriu o
    /// app volta com números menores, e sem isso seria ignorado até a hora
    /// certa alcançar a errada.
    pub fn expire(&mut self, now_ms: u64) -> bool {
        let limit = OFFLINE_AFTER_SECS * 1000;
        let mut changed = false;
        for entry in self.entries.values_mut() {
            if entry.online && now_ms.saturating_sub(entry.heard_at_ms) > limit {
                entry.online = false;
                entry.presence = None;
                entry.presence_seq = 0;
                entry.start_over();
                changed = true;
            }
        }
        changed
    }

    /// O perfil conhecido de um membro, pra guardar no disco.
    pub fn profile_of(&self, id: &str, last_seen_ms: u64) -> Option<KnownMember> {
        let entry = self.entries.get(id)?;
        Some(KnownMember {
            name: entry.name.clone()?,
            avatar: entry.avatar.clone(),
            banner: entry.banner.clone(),
            motion: entry.live_motion(),
            last_seen_ms,
        })
    }

    /// A lista pro front: eu primeiro, depois quem está online e por fim quem
    /// está offline, cada grupo em ordem alfabética.
    pub fn snapshot(&self, me: MemberView) -> Vec<MemberView> {
        let mut others: Vec<MemberView> = self
            .entries
            .iter()
            .filter(|(id, _)| **id != me.id)
            .map(|(id, e)| {
                let p = e.presence.clone().unwrap_or(Presence {
                    seq: 0,
                    channel: None,
                    mic: false,
                    cam: false,
                    screen: false,
                });
                MemberView {
                    id: id.clone(),
                    name: e.name.clone().unwrap_or_else(|| short_id(id)),
                    avatar: e.avatar.clone(),
                    banner: e.banner.clone(),
                    motion: e.live_motion(),
                    online: e.online,
                    is_me: false,
                    channel: if e.online { p.channel } else { None },
                    mic: e.online && p.mic,
                    cam: e.online && p.cam,
                    screen: e.online && p.screen,
                }
            })
            .collect();
        others.sort_by(|a, b| {
            b.online
                .cmp(&a.online)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let mut list = Vec::with_capacity(others.len() + 1);
        list.push(me);
        list.extend(others);
        list
    }
}

/// O estado visível de uma presença, sem o número de sequência.
fn presence_state(p: &Presence) -> Presence {
    Presence {
        seq: 0,
        ..p.clone()
    }
}

/// Só o fim do id: na tela enquanto o nome não chegou, e no registro, que não guarda o inteiro.
pub(crate) fn short_id(id: &str) -> String {
    let tail: String = id
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> MemberView {
        MemberView {
            id: "eu".into(),
            name: "Você".into(),
            avatar: None,
            banner: None,
            motion: None,
            online: true,
            is_me: true,
            channel: None,
            mic: true,
            cam: false,
            screen: false,
        }
    }

    fn presence(seq: u64, channel: Option<&str>) -> Presence {
        Presence {
            seq,
            channel: channel.map(Into::into),
            mic: true,
            cam: false,
            screen: false,
        }
    }

    fn profile(seq: u64, name: &str) -> Profile {
        Profile {
            seq,
            name: name.into(),
            avatar: None,
        }
    }

    #[test]
    fn quem_anuncia_aparece_online_no_canal() {
        let mut book = PresenceBook::default();
        assert!(book.apply_profile("bia", profile(1, "Bia"), 1_000));
        assert!(book.apply_presence("bia", presence(2, Some("Geral")), 1_000));
        let list = book.snapshot(me());
        assert_eq!(list[0].id, "eu");
        assert_eq!(list[1].name, "Bia");
        assert!(list[1].online);
        assert_eq!(list[1].channel.as_deref(), Some("Geral"));
    }

    #[test]
    fn anuncio_repetido_nao_conta_como_mudanca() {
        let mut book = PresenceBook::default();
        assert!(book.apply_presence("bia", presence(1, Some("Geral")), 1_000));
        assert!(!book.apply_presence("bia", presence(2, Some("Geral")), 6_000));
    }

    #[test]
    fn anuncio_atrasado_e_ignorado() {
        let mut book = PresenceBook::default();
        book.apply_presence("bia", presence(5, Some("Jogatina")), 1_000);
        assert!(!book.apply_presence("bia", presence(4, Some("Geral")), 2_000));
        assert_eq!(book.snapshot(me())[1].channel.as_deref(), Some("Jogatina"));
    }

    #[test]
    fn quem_some_por_15_segundos_fica_offline() {
        let mut book = PresenceBook::default();
        book.apply_presence("bia", presence(1, Some("Geral")), 1_000);
        assert!(!book.expire(10_000));
        assert!(book.expire(16_001));
        let bia = &book.snapshot(me())[1];
        assert!(!bia.online);
        assert_eq!(bia.channel, None);
    }

    #[test]
    fn quem_acertou_o_relogio_e_reabriu_volta_a_aparecer() {
        let mut book = PresenceBook::default();
        // Relógio adiantado: a sequência sai lá da frente.
        book.apply_presence("caio", presence(9_000, Some("Geral")), 1_000);
        book.apply_profile("caio", profile(9_001, "Caio"), 1_000);
        // Acertou a hora e reabriu: os números voltam pra trás.
        assert!(!book.apply_presence("caio", presence(10, Some("Geral")), 8_000));
        // Passado o tempo de offline, ele é aceito de novo.
        assert!(book.expire(17_000));
        assert!(book.apply_presence("caio", presence(11, Some("Geral")), 18_000));
        assert!(book.apply_profile("caio", profile(12, "Caio C."), 18_000));
        let caio = &book.snapshot(me())[1];
        assert!(caio.online);
        assert_eq!(caio.name, "Caio C.");
    }

    #[test]
    fn so_a_presenca_poe_online_e_ja_vem_com_o_canal() {
        let mut book = PresenceBook::default();
        let bia = |book: &PresenceBook| book.snapshot(me())[1].clone();
        // O perfil chegou antes: aparece o nome, sem "online sem canal".
        assert!(book.apply_profile("bia", profile(2, "Bia"), 1_000));
        assert!(!bia(&book).online);
        assert_eq!(bia(&book).name, "Bia");
        assert!(book.apply_presence("bia", presence(1, Some("geral")), 1_100));
        assert!(bia(&book).online);
        assert_eq!(bia(&book).channel.as_deref(), Some("geral"));

        // O perfil não derruba nem muda o canal de quem está online.
        assert!(book.apply_profile("bia", profile(3, "Bia B."), 2_000));
        assert!(bia(&book).online);
        assert_eq!(bia(&book).channel.as_deref(), Some("geral"));

        // Saiu, e um perfil atrasado chega depois: continua offline.
        assert!(book.expire(20_000));
        book.apply_profile("bia", profile(9_000, "Bia B."), 21_000);
        assert!(!bia(&book).online);
        // Voltou com o relógio acertado (números menores): aparece, e o nome
        // novo não é barrado pelo perfil atrasado.
        assert!(book.apply_presence("bia", presence(10, Some("geral")), 22_000));
        assert!(book.apply_profile("bia", profile(11, "Beatriz"), 22_000));
        assert!(bia(&book).online);
        assert_eq!(bia(&book).name, "Beatriz");
        // E quem só manda presença não some.
        for n in 1..10 {
            let now = 22_000 + n * 5_000;
            assert!(!book.apply_presence("bia", presence(11 + n, Some("geral")), now));
            assert!(!book.expire(now));
        }
        assert!(bia(&book).online);
    }

    #[test]
    fn membro_conhecido_comeca_offline_com_nome() {
        let mut known = KnownMembers::new();
        known.insert(
            "mari".into(),
            KnownMember {
                name: "Mari".into(),
                avatar: None,
                banner: None,
                motion: None,
                last_seen_ms: 1,
            },
        );
        let book = PresenceBook::from_known(&known);
        let mari = &book.snapshot(me())[1];
        assert_eq!(mari.name, "Mari");
        assert!(!mari.online);
    }

    #[test]
    fn banner_e_animacao_faltam_ate_chegar_e_somem_quando_tirados() {
        use crate::photo::fake;
        let id = |seed| iroh::SecretKey::from_bytes(&[seed; 32]).public().to_z32();
        let (bia, leo) = (id(1), id(2));
        let mut book = PresenceBook::default();
        for who in [&bia, &leo] {
            book.apply_presence(who, presence(1, None), 0);
            book.apply_profile(who, profile(1, "x"), 0);
        }
        let banner = format!("data:image/jpeg;base64,{}", fake::base64(&fake::jpeg(9, 9)));
        let frames = [(50, fake::jpeg(9, 9)), (50, fake::jpeg(9, 9))];
        let moving = motion::pack(&frames).unwrap();
        let marks = (parts::mark(banner.as_bytes()), parts::mark(&moving));

        assert!(!book.hear_marks(&bia, None, None), "um app antigo");
        assert!(!book.hear_marks(&bia, Some(0), Some(0)), "nunca teve");
        assert!(book.needs().is_empty());
        // O mesmo banner nos dois é uma falta só, com dois que têm.
        assert!(!book.hear_marks(&bia, Some(marks.0), Some(marks.1)));
        assert!(!book.hear_marks(&leo, Some(marks.0), Some(0)));
        let needs = book.needs();
        assert_eq!(needs.len(), 2);
        let [image, frames] = [Kind::Banner, Kind::Motion].map(|kind| {
            let need = needs.iter().find(|need| need.key.kind == kind);
            need.unwrap().clone()
        });
        assert_eq!((image.holders.len(), frames.holders.len()), (2, 1));

        assert!(book.keep(image.key, b"javascript:1".to_vec()).is_empty());
        assert_eq!(book.keep(image.key, banner.clone().into()).len(), 2);
        assert_eq!(
            book.keep(frames.key, moving.to_vec()),
            std::slice::from_ref(&bia)
        );
        assert!(book.needs().is_empty() && !book.wants(image.key));
        assert!(book.keep(image.key, banner.clone().into()).is_empty());
        let saved = book.profile_of(&bia, 1).unwrap();
        assert_eq!((saved.banner, saved.motion), (Some(banner), Some(moving)));

        // Trocou a foto: a animação antiga não pode tocar por cima da nova.
        assert!(book.hear_marks(&bia, Some(marks.0), Some(7)));
        let saved = book.profile_of(&bia, 1).unwrap();
        assert!(saved.motion.is_none() && saved.banner.is_some());
        assert!(book.wants(Key {
            mark: 7,
            ..frames.key
        }));
        assert!(!book.hear_marks(&bia, Some(marks.0), Some(0)));
        assert!(book.hear_marks(&bia, Some(0), Some(0)));
        assert!(book.profile_of(&bia, 1).unwrap().banner.is_none());

        // De quem saiu não se pede nada.
        book.hear_marks(&leo, Some(8), Some(9));
        assert_eq!(book.needs().len(), 2);
        book.expire(1_000_000);
        assert!(book.needs().is_empty());
    }

    #[test]
    fn so_pede_o_perfil_que_mudou_e_um_por_vez() {
        let id = |seed| iroh::SecretKey::from_bytes(&[seed; 32]).public().to_z32();
        let key = |id: &str| *PublicKey::from_z32(id).unwrap().as_bytes();
        let (bia, leo) = (id(1), id(2));
        let saved = |name: &str| KnownMember {
            name: name.into(),
            avatar: None,
            banner: None,
            motion: None,
            last_seen_ms: 1,
        };
        let known = KnownMembers::from([(bia.clone(), saved("Bia")), (leo.clone(), saved("Leo"))]);
        let mut book = PresenceBook::from_known(&known);
        let mark = |name| Some(parts::profile_mark(name, None));
        for who in [&bia, &leo] {
            book.apply_presence(who, presence(1, None), 0);
            assert!(!book.asks_for_profiles(who));
        }
        assert!(book.someone_cannot_ask());
        // O que está no disco confere: conta como vista, uma vez, e nada é pedido.
        assert!(book.hear_profile_mark(&bia, mark("Bia")));
        assert!(!book.hear_profile_mark(&bia, mark("Bia")));
        assert!(book.someone_cannot_ask(), "falta saber do Leo");
        assert!(book.hear_profile_mark(&leo, mark("Leo")));
        assert!(!book.someone_cannot_ask());
        assert_eq!(book.next_profile_ask(60_000), None);

        // Os dois trocaram: dá um tempo pro perfil chegar sozinho, e pede um de cada vez.
        let new = [(&bia, mark("Beatriz")), (&leo, mark("Leonardo"))];
        for (who, mark) in new {
            assert!(!book.hear_profile_mark(who, mark));
        }
        assert_eq!(book.next_profile_ask(100_000), None);
        let mut asked = [100_500, 100_501].map(|now| book.next_profile_ask(now).unwrap());
        asked.sort();
        let mut all = new.map(|(who, mark)| (key(who), mark.unwrap()));
        all.sort();
        assert_eq!(asked, all);
        assert_eq!(book.next_profile_ask(100_502), None);
        // Um chegou. O outro é pedido de novo, cada vez mais devagar.
        assert!(book.apply_profile(&bia, profile(5, "Beatriz"), 101_000));
        for (early, due) in [(103_000, 104_000), (113_000, 114_000), (133_000, 134_000)] {
            assert_eq!(book.next_profile_ask(early), None);
            assert_eq!(book.next_profile_ask(due).unwrap().0, key(&leo));
        }

        // Reabriu com um app antigo: não se pede nada, e o perfil volta a ir sozinho.
        assert!(book.expire(200_000));
        book.apply_presence(&leo, presence(1, None), 201_000);
        assert!(book.someone_cannot_ask() && !book.asks_for_profiles(&leo));
        assert_eq!(book.next_profile_ask(300_000), None);
    }

    #[test]
    fn online_vem_antes_de_offline() {
        let mut book = PresenceBook::default();
        book.apply_profile("ana", profile(1, "Ana"), 1_000);
        book.apply_presence("ana", presence(2, None), 1_000);
        book.apply_profile("zeca", profile(1, "Zeca"), 20_000);
        book.apply_presence("zeca", presence(2, None), 20_000);
        book.expire(20_000);
        let list = book.snapshot(me());
        assert_eq!(list[1].name, "Zeca");
        assert_eq!(list[2].name, "Ana");
    }

    #[test]
    fn lista_cheia_esquece_quem_sumiu_ha_mais_tempo_e_nunca_quem_esta_online() {
        let known: KnownMembers = (0..MAX_MEMBERS as u64 + 10)
            .map(|n| {
                let member = KnownMember {
                    name: format!("Antigo {n}"),
                    avatar: None,
                    banner: None,
                    motion: None,
                    last_seen_ms: n,
                };
                // Os ids vão ao contrário, pra ordem deles não ajudar.
                (format!("k{:03}", 999 - n), member)
            })
            .collect();
        let mut book = PresenceBook::from_known(&known);
        assert_eq!(book.entries.len(), MAX_MEMBERS);
        assert!(!book.contains("k990"), "visto em 9, saiu");
        assert!(book.contains("k989"), "visto em 10, ficou");

        // Chegou gente nova: sai o mais antigo, não quem está online.
        assert!(book.apply_presence("k989", presence(1, None), 1_000));
        assert!(book.apply_presence("novo", presence(1, None), 1_000));
        assert!(book.contains("k989") && !book.contains("k988"));

        // Cheia de gente online: ninguém sai, quem chegou por último espera.
        for n in 0..MAX_MEMBERS {
            book.apply_presence(&format!("n{n}"), presence(1, None), 2_000);
        }
        assert_eq!(book.entries.len(), MAX_MEMBERS);
        assert!(book.contains("k989") && book.contains("novo"));
        assert!(!book.apply_presence("extra", presence(1, None), 3_000));
        assert!(!book.apply_profile("extra", profile(2, "Extra"), 3_000));
        // Alguém saiu: abriu vaga.
        book.expire(16_500);
        assert!(book.apply_presence("extra", presence(3, None), 16_500));
        assert!(book.contains("extra"));
        assert_eq!(book.entries.len(), MAX_MEMBERS);
    }
}
