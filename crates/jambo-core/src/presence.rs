//! Quem está online e onde.
//!
//! Lógica pura, sem rede: recebe as mensagens já abertas e o horário, e
//! responde se algo mudou. Assim dá pra testar tudo sem abrir conexão.
//!
//! O horário é de um contador que só anda pra frente (milissegundos desde que
//! o app abriu), não o do Windows: acertar o relógio do PC com o app aberto
//! não pode derrubar nem congelar a lista.

use std::collections::BTreeMap;

use crate::{
    config::OFFLINE_AFTER_SECS,
    store::KnownMembers,
    views::MemberView,
    wire::{Presence, Profile},
};

#[derive(Debug, Clone, Default)]
struct Entry {
    name: Option<String>,
    avatar: Option<String>,
    presence: Option<Presence>,
    presence_seq: u64,
    profile_seq: u64,
    heard_at_ms: u64,
    online: bool,
}

/// O que o PC sabe sobre os outros membros.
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
                let entry = Entry {
                    name: Some(m.name.clone()),
                    avatar: m.avatar.clone(),
                    ..Entry::default()
                };
                (id.clone(), entry)
            })
            .collect();
        Self { entries }
    }

    /// Aplica um anúncio de presença. Devolve `true` se algo visível mudou.
    pub fn apply_presence(&mut self, id: &str, presence: Presence, now_ms: u64) -> bool {
        let entry = self.entries.entry(id.to_owned()).or_default();
        if presence.seq <= entry.presence_seq {
            return false;
        }
        let changed = !entry.online || entry.presence.as_ref() != Some(&presence_state(&presence));
        entry.presence_seq = presence.seq;
        entry.presence = Some(presence_state(&presence));
        entry.heard_at_ms = now_ms;
        entry.online = true;
        changed
    }

    /// Aplica nome e foto. Devolve `true` se algo visível mudou.
    pub fn apply_profile(&mut self, id: &str, profile: Profile, now_ms: u64) -> bool {
        let entry = self.entries.entry(id.to_owned()).or_default();
        if profile.seq <= entry.profile_seq {
            return false;
        }
        let changed = entry.name.as_deref() != Some(profile.name.as_str())
            || entry.avatar != profile.avatar
            || !entry.online;
        entry.profile_seq = profile.seq;
        entry.name = Some(profile.name);
        entry.avatar = profile.avatar;
        entry.heard_at_ms = now_ms;
        entry.online = true;
        changed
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
                entry.profile_seq = 0;
                changed = true;
            }
        }
        changed
    }

    /// Nome e foto conhecidos de um membro, pra guardar no disco.
    pub fn profile_of(&self, id: &str) -> Option<(String, Option<String>)> {
        let entry = self.entries.get(id)?;
        Some((entry.name.clone()?, entry.avatar.clone()))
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

/// Mostra o fim do id enquanto o nome não chegou.
fn short_id(id: &str) -> String {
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
    fn membro_conhecido_comeca_offline_com_nome() {
        let mut known = KnownMembers::new();
        known.insert(
            "mari".into(),
            crate::store::KnownMember {
                name: "Mari".into(),
                avatar: None,
                last_seen_ms: 1,
            },
        );
        let book = PresenceBook::from_known(&known);
        let mari = &book.snapshot(me())[1];
        assert_eq!(mari.name, "Mari");
        assert!(!mari.online);
    }

    #[test]
    fn online_vem_antes_de_offline() {
        let mut book = PresenceBook::default();
        book.apply_profile("ana", profile(1, "Ana"), 1_000);
        book.apply_profile("zeca", profile(1, "Zeca"), 20_000);
        book.expire(20_000);
        let list = book.snapshot(me());
        assert_eq!(list[1].name, "Zeca");
        assert_eq!(list[2].name, "Ana");
    }
}
