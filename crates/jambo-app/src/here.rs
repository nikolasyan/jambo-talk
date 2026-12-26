//! Quem está no canal comigo, juntando o que a presença diz com o que a voz mostra.
//!
//! A presença viaja pelo gossip e a voz vai direto de um PC pro outro. Se o gossip engasga,
//! o núcleo marca a pessoa como offline depois de uns segundos, mesmo com a voz perfeita.
//! Então offline, sozinho, não quer dizer que saiu: enquanto a voz estiver de pé, a pessoa
//! fica "segurada" no canal. Sair de verdade é estar online em outro lugar, ou offline e
//! sem voz.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use jambo_core::MemberView;

use crate::io::PeerId;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Here {
    /// Quem está no canal, sem contar você. Inclui os segurados.
    pub ids: BTreeSet<PeerId>,
    /// Dos que estão aí, quem só continua pela voz.
    pub held: BTreeSet<PeerId>,
}

pub(crate) fn who_is_here(
    members: &[MemberView],
    channel: &str,
    before: Option<&Here>,
    voice_up: impl Fn(&str) -> bool,
) -> Here {
    let mut here = Here::default();
    for m in members.iter().filter(|m| !m.is_me) {
        let was_here = before.is_some_and(|b| b.ids.contains(&m.id));
        if m.online && m.channel.as_deref() == Some(channel) {
            here.ids.insert(m.id.clone());
        } else if !m.online && was_here && voice_up(&m.id) {
            here.ids.insert(m.id.clone());
            here.held.insert(m.id.clone());
        }
    }
    here
}

/// Troca os segurados pelo que eram, na mesma ordem do núcleo: você, quem está online e
/// quem está offline, cada parte por nome. Nome, foto e banner valem os de agora.
pub(crate) fn with_held(
    members: &[MemberView],
    held: &BTreeMap<PeerId, MemberView>,
) -> Vec<MemberView> {
    let mut shown: Vec<MemberView> = members
        .iter()
        .map(|m| match held.get(&m.id) {
            Some(was) => MemberView {
                name: m.name.clone(),
                avatar: m.avatar.clone(),
                banner: m.banner.clone(),
                motion: m.motion.clone(),
                ..was.clone()
            },
            None => m.clone(),
        })
        .collect();
    if !held.is_empty() {
        shown.sort_by_cached_key(|m| (Reverse(m.is_me), Reverse(m.online), m.name.to_lowercase()));
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: &str, online: bool, channel: Option<&str>) -> MemberView {
        MemberView {
            id: id.into(),
            name: id.into(),
            avatar: None,
            banner: None,
            motion: None,
            online,
            is_me: id == "eu",
            channel: channel.map(Into::into),
            mic: online,
            cam: false,
            screen: false,
        }
    }

    fn inside(id: &str) -> MemberView {
        person(id, true, Some("geral"))
    }

    fn offline(id: &str) -> MemberView {
        person(id, false, None)
    }

    /// Passa as listas uma a uma, como a presença faria.
    fn follow(steps: &[(&[MemberView], &[&str])]) -> Here {
        steps
            .iter()
            .fold(None, |here: Option<Here>, (members, voice)| {
                let up = |id: &str| voice.contains(&id);
                Some(who_is_here(members, "geral", here.as_ref(), up))
            })
            .unwrap()
    }

    fn ids(here: &Here) -> Vec<&str> {
        here.ids.iter().map(String::as_str).collect()
    }

    #[test]
    fn nao_conta_voce() {
        let here = follow(&[(&[inside("eu"), inside("ana")], &[])]);
        assert_eq!(ids(&here), ["ana"]);
    }

    #[test]
    fn offline_com_a_voz_de_pe_fica_lista_apos_lista() {
        let here = follow(&[
            (&[inside("ana")], &[]),
            (&[offline("ana")], &["ana"]),
            (&[offline("ana")], &["ana"]),
        ]);
        assert_eq!(ids(&here), ["ana"]);
        assert!(here.held.contains("ana"));
    }

    #[test]
    fn offline_e_sem_voz_sai() {
        let here = follow(&[(&[inside("ana")], &[]), (&[offline("ana")], &[])]);
        assert!(here.ids.is_empty());
    }

    #[test]
    fn todos_offline_de_uma_vez_fica_so_quem_eu_ainda_ouco() {
        let all = ["ana", "bia", "caio"];
        let here = follow(&[
            (&all.map(inside), &[]),
            (&all.map(offline), &["ana", "caio"]),
        ]);
        assert_eq!(ids(&here), ["ana", "caio"]);
    }

    #[test]
    fn online_em_outro_lugar_saiu_mesmo_com_a_voz_de_pe() {
        for at in [Some("jogos"), None] {
            let gone = [person("ana", true, at)];
            let direct = follow(&[(&[inside("ana")], &[]), (&gone, &["ana"])]);
            let held = follow(&[
                (&[inside("ana")], &[]),
                (&[offline("ana")], &["ana"]),
                (&gone, &["ana"]),
            ]);
            assert!(direct.ids.is_empty() && held.ids.is_empty(), "{at:?}");
        }
    }

    #[test]
    fn voltou_de_vez_deixa_de_ser_segurado() {
        let here = follow(&[
            (&[inside("ana")], &[]),
            (&[offline("ana")], &["ana"]),
            (&[inside("ana")], &["ana"]),
        ]);
        assert_eq!(ids(&here), ["ana"]);
        assert!(here.held.is_empty());
    }

    #[test]
    fn nao_segura_quem_nunca_esteve_nem_quem_sumiu_da_lista() {
        assert!(follow(&[(&[offline("ana")], &["ana"])]).ids.is_empty());
        let gone = follow(&[(&[inside("ana")], &[]), (&[inside("eu")], &["ana"])]);
        assert!(gone.ids.is_empty());
    }

    #[test]
    fn quem_ja_saiu_nao_volta_so_por_estar_offline_com_a_voz_fechando() {
        let here = follow(&[
            (&[inside("ana")], &[]),
            (&[person("ana", true, None)], &["ana"]),
            (&[offline("ana")], &["ana"]),
        ]);
        assert!(here.ids.is_empty());
    }

    #[test]
    fn segurado_fica_entre_os_online_com_o_nome_de_agora() {
        let list = [inside("eu"), inside("caio"), offline("ana"), offline("bia")];
        let mut renamed = list.clone();
        renamed[2].name = "Aninha".into();
        let held = BTreeMap::from([("ana".to_owned(), inside("ana"))]);
        let shown = with_held(&renamed, &held);
        let names: Vec<_> = shown.iter().map(|m| (m.name.as_str(), m.online)).collect();
        let expected = [
            ("eu", true),
            ("Aninha", true),
            ("caio", true),
            ("bia", false),
        ];
        assert_eq!(names, expected);
    }
}
