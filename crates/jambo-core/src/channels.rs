//! Nome do grupo e canais de voz, criados e renomeados pela galera.
//!
//! Não existe servidor pra guardar a lista oficial, então cada PC guarda a
//! sua cópia e elas convergem sozinhas: toda mudança leva um carimbo
//! ([`Stamp`]: horário e autor) e, quando duas cópias discordam, vale a
//! mudança mais recente. Isso é um "registro de última escrita" por campo.
//!
//! - Canal apagado não some da lista: vira uma lápide (`deleted = true`, sem
//!   o nome). Assim quem estava offline e volta com a cópia velha não
//!   ressuscita o canal: entre apagado e vivo, apagado ganha sempre. Um id
//!   nunca é reaproveitado, então não há como "desapagar".
//! - Só as [`MAX_TOMBSTONES`] lápides mais recentes ficam. Se alguém volta
//!   depois disso com um canal apagado há muito tempo, ele reaparece, e é só
//!   apagar de novo. É o erro barato: o contrário seria sumir com canal vivo.
//! - Cada canal tem um id fixo; renomear muda só o nome, então quem está
//!   dentro continua dentro.
//! - O canal Geral (`GENERAL_ID`) sempre existe e não pode ser apagado.
//! - Mudança com carimbo muito à frente do nosso relógio (mais que
//!   [`MAX_CLOCK_SKEW_MS`]) é ignorada. Sem isso, um PC com o relógio no
//!   futuro faria a mudança dele ganhar pra sempre. Quando quem errou a hora
//!   acerta o relógio, as mudanças dele voltam pro presente.
//!
//! O estado inteiro é pequeno, então ele vai inteiro no gossip de tempos em
//! tempos, e cada PC funde o que recebe com o que tem. São no máximo
//! [`MAX_ENTRIES`] canais, vivos e apagados: cabe numa mensagem e é o que a
//! 0.1.1 aceita guardar.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    config::{self, MAX_CLOCK_SKEW_MS},
    error::{CoreError, Result},
    names,
    views::ChannelView,
};

/// Id do canal que todo grupo tem desde o começo.
pub const GENERAL_ID: &str = "geral";

/// Máximo de canais vivos que dá pra criar no grupo.
pub const MAX_CHANNELS: usize = 24;

/// Máximo de canais guardados, contando os apagados. A 0.1.1 não aceita canal
/// novo depois disso.
const MAX_ENTRIES: usize = 96;

/// Máximo de lápides guardadas. Com os [`MAX_CHANNELS`] vivos, cabe em
/// [`MAX_ENTRIES`].
const MAX_TOMBSTONES: usize = 64;

/// Tamanho máximo do id de um canal e do autor de uma mudança.
const MAX_ID_LEN: usize = 64;

/// O nome de um canal que chegou sem nome que valha.
const NO_NAME: &str = "Canal";

/// Quando e por quem uma mudança foi feita. Compara pelo horário e, no
/// empate, pelo autor, pra todos os PCs escolherem o mesmo vencedor.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Stamp {
    pub at_ms: u64,
    pub by: String,
}

impl Stamp {
    pub fn new(at_ms: u64, by: &str) -> Self {
        Self {
            at_ms,
            by: by.to_owned(),
        }
    }

    /// O carimbo de uma mudança feita aqui por cima de `current`. Com o
    /// relógio daqui atrasado, o horário puro perderia pra mudança que a
    /// pessoa está vendo e acabou de trocar.
    pub(crate) fn after(self, current: &Stamp) -> Self {
        Self {
            at_ms: self.at_ms.max(current.at_ms.saturating_add(1)),
            ..self
        }
    }

    /// Ninguém mudou ainda: é o valor de fábrica.
    pub(crate) fn is_zero(&self) -> bool {
        self.at_ms == 0 && self.by.is_empty()
    }
}

/// Um valor com o carimbo da última mudança.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lww<T> {
    pub value: T,
    pub stamp: Stamp,
}

impl<T: Clone + Ord> Lww<T> {
    pub(crate) fn new(value: T, stamp: Stamp) -> Self {
        Self { value, stamp }
    }

    /// Um valor que perde de qualquer mudança feita por alguém.
    pub(crate) fn unset(value: T) -> Self {
        Self::new(value, Stamp::default())
    }

    /// Fica com o mais recente, ignorando carimbos depois de `limit_ms`. Com
    /// carimbos iguais vale o maior valor, só pra todos escolherem o mesmo.
    pub(crate) fn merge(&mut self, other: &Lww<T>, limit_ms: u64) {
        if other.stamp.at_ms <= limit_ms
            && !other.stamp.is_zero()
            && (&other.stamp, &other.value) > (&self.stamp, &self.value)
        {
            *self = other.clone();
        }
    }
}

/// Um canal de voz.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub name: Lww<String>,
    pub deleted: Lww<bool>,
    /// Ordem na lista: quando foi criado. Zero nos apagados.
    pub created_ms: u64,
}

impl Channel {
    fn live(name: Lww<String>, created: Stamp) -> Self {
        Self {
            name,
            created_ms: created.at_ms,
            deleted: Lww::new(false, created),
        }
    }

    /// Um canal apagado. Só importa quando: o resto é igual em todo PC.
    fn tombstone(deleted: Stamp) -> Self {
        Self {
            name: Lww::unset(String::new()),
            deleted: Lww::new(true, deleted),
            created_ms: 0,
        }
    }

    fn merge(&mut self, other: &Channel, limit_ms: u64) {
        match (self.deleted.value, other.deleted.value) {
            (true, false) => {}
            (false, true) => {
                if other.deleted.stamp.at_ms <= limit_ms {
                    *self = other.clone();
                }
            }
            (true, true) => self.deleted.merge(&other.deleted, limit_ms),
            (false, false) => {
                self.deleted.merge(&other.deleted, limit_ms);
                self.name.merge(&other.name, limit_ms);
                // Só difere se o canal nasceu com a hora errada e cada PC
                // acertou por conta própria.
                self.created_ms = self.created_ms.min(other.created_ms);
            }
        }
    }

    /// Deixa dentro dos limites o que veio de fora. `None` se o id não serve.
    fn clean(self, id: &str) -> Option<Self> {
        if id == GENERAL_ID {
            return Some(general(clean_name(self.name, "Geral")));
        }
        if !valid_id(id) {
            return None;
        }
        let mut deleted_at = self.deleted.stamp;
        if !valid_author(&deleted_at.by) {
            deleted_at.by.clear();
        }
        Some(if self.deleted.value {
            Self::tombstone(deleted_at)
        } else {
            Self {
                name: clean_name(self.name, NO_NAME),
                deleted: Lww::new(false, deleted_at),
                created_ms: self.created_ms,
            }
        })
    }
}

/// O canal Geral, que nunca é apagado.
fn general(name: Lww<String>) -> Channel {
    Channel::live(name, Stamp::default())
}

/// O nome do grupo e todos os canais, inclusive os apagados.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupState {
    pub name: Lww<String>,
    pub channels: BTreeMap<String, Channel>,
}

impl Default for GroupState {
    /// O grupo novo: o nome do build e só o canal Geral, com carimbo zero,
    /// pra qualquer mudança feita por alguém valer mais.
    fn default() -> Self {
        let geral = general(Lww::unset("Geral".to_owned()));
        Self {
            name: Lww::unset(config::group_name().to_owned()),
            channels: BTreeMap::from([(GENERAL_ID.to_owned(), geral)]),
        }
    }
}

impl GroupState {
    /// Deixa dentro dos limites um estado que veio da rede ou do disco: nomes
    /// cortados, carimbos e ids que não existem de verdade fora.
    ///
    /// É sempre a mesma conta pra mesma entrada, então dois PCs que recebem a
    /// mesma coisa continuam iguais. Um canal ruim não derruba o resto: a
    /// 0.1.1 aceitava nomes sem conferir e repassa até hoje os que recebeu. A
    /// quantidade de canais não é motivo pra recusar pelo mesmo motivo (um PC
    /// com a 0.1.1 pode ter centenas de apagados): quem corta é o
    /// [`prune`](GroupState::prune).
    pub(crate) fn clean(self) -> Self {
        let mut channels: BTreeMap<String, Channel> = self
            .channels
            .into_iter()
            .filter_map(|(id, channel)| Some((id.clone(), channel.clean(&id)?)))
            .collect();
        channels
            .entry(GENERAL_ID.to_owned())
            .or_insert_with(|| general(Lww::unset("Geral".to_owned())));
        Self {
            name: clean_name(self.name, config::group_name()),
            channels,
        }
    }

    /// Traz pro presente os carimbos que ficaram no futuro. Só acontece com o
    /// que foi mudado aqui com o relógio adiantado, depois que a pessoa acerta
    /// a hora: os outros recusam essas mudanças, e este PC ficaria diferente
    /// deles até o futuro chegar.
    ///
    /// Só chame sabendo que a hora daqui está certa. Com o relógio atrasado,
    /// tudo o que é recente parece futuro, e isto rebaixaria as mudanças de
    /// todo mundo.
    pub(crate) fn settle(&mut self, now_ms: u64) {
        let limit = latest(now_ms);
        let fix = |at_ms: &mut u64| {
            if *at_ms > limit {
                *at_ms = now_ms;
            }
        };
        fix(&mut self.name.stamp.at_ms);
        for channel in self.channels.values_mut() {
            fix(&mut channel.name.stamp.at_ms);
            fix(&mut channel.deleted.stamp.at_ms);
            fix(&mut channel.created_ms);
        }
    }

    /// Funde o estado que chegou de outro PC, já limpo, com `now_ms` sendo o
    /// nosso relógio. Devolve `true` se algo visível mudou.
    ///
    /// Receber de novo uma lápide que saiu daqui não muda nada: ela entra e
    /// sai na mesma conta.
    pub(crate) fn merge(&mut self, other: &GroupState, now_ms: u64) -> bool {
        let before = self.visible();
        let limit = latest(now_ms);
        self.name.merge(&other.name, limit);
        // Um estado de fora nunca toma o lugar dos canais daqui: até a v0.2.1, 96 canais
        // inventados com data antiga expulsavam todos, até o Geral.
        let mut room = MAX_ENTRIES.saturating_sub(self.live().count());
        for (id, theirs) in &other.channels {
            if let Some(mine) = self.channels.get_mut(id) {
                mine.merge(theirs, limit);
            } else if theirs.name.stamp.at_ms.max(theirs.deleted.stamp.at_ms) <= limit {
                if !theirs.deleted.value {
                    if room == 0 {
                        continue;
                    }
                    room -= 1;
                }
                self.channels.insert(id.clone(), theirs.clone());
            }
        }
        // O Geral nunca fica apagado, mesmo que alguém mande isso.
        if let Some(geral) = self.channels.get_mut(GENERAL_ID) {
            geral.deleted = Lww::unset(false);
        }
        self.prune();
        before != self.visible()
    }

    /// Cria um canal e devolve o id dele.
    pub fn create(&mut self, name: &str, stamp: Stamp) -> Result<String> {
        let name = names::check(name)?;
        if self.live().count() >= MAX_CHANNELS {
            return Err(CoreError::TooManyChannels { max: MAX_CHANNELS });
        }
        let id = format!("c{}-{}", stamp.at_ms, &stamp.by[..stamp.by.len().min(6)]);
        let channel = Channel::live(Lww::new(name, stamp.clone()), stamp);
        self.channels.insert(id.clone(), channel);
        Ok(id)
    }

    /// Troca o nome de um canal.
    pub fn rename(&mut self, id: &str, name: &str, stamp: Stamp) -> Result<()> {
        let name = names::check(name)?;
        let channel = self
            .channels
            .get_mut(id)
            .filter(|c| !c.deleted.value)
            .ok_or_else(|| CoreError::UnknownChannel(id.to_owned()))?;
        channel.name = Lww::new(name, stamp.after(&channel.name.stamp));
        Ok(())
    }

    /// Apaga um canal. O Geral não pode.
    pub fn delete(&mut self, id: &str, stamp: Stamp) -> Result<()> {
        if id == GENERAL_ID {
            return Err(CoreError::CannotDeleteGeneral);
        }
        let channel = self
            .channels
            .get_mut(id)
            .ok_or_else(|| CoreError::UnknownChannel(id.to_owned()))?;
        // Se outra pessoa apagou antes, já está feito.
        if !channel.deleted.value {
            *channel = Channel::tombstone(stamp.after(&channel.deleted.stamp));
            self.prune();
        }
        Ok(())
    }

    /// Troca o nome do grupo.
    pub fn rename_group(&mut self, name: &str, stamp: Stamp) -> Result<()> {
        self.name = Lww::new(names::check(name)?, stamp.after(&self.name.stamp));
        Ok(())
    }

    /// Confere se o canal existe e não foi apagado.
    pub fn is_live(&self, id: &str) -> bool {
        self.channels.get(id).is_some_and(|c| !c.deleted.value)
    }

    /// Os canais vivos, na ordem em que foram criados.
    pub fn views(&self) -> Vec<ChannelView> {
        self.live_by_age()
            .into_iter()
            .map(|(id, c)| ChannelView {
                id: id.clone(),
                name: c.name.value.clone(),
            })
            .collect()
    }

    fn live(&self) -> impl Iterator<Item = (&String, &Channel)> {
        self.channels.iter().filter(|(_, c)| !c.deleted.value)
    }

    fn live_by_age(&self) -> Vec<(&String, &Channel)> {
        let mut live: Vec<(&String, &Channel)> = self.live().collect();
        live.sort_by(|a, b| a.1.created_ms.cmp(&b.1.created_ms).then(a.0.cmp(b.0)));
        live
    }

    /// O que a pessoa vê.
    fn visible(&self) -> (String, Vec<ChannelView>) {
        (self.name.value.clone(), self.views())
    }

    /// Corta o que passa dos tetos. Canal vivo nunca perde lugar pra lápide:
    /// com vivos demais (vários PCs criaram offline e se juntaram), sobram
    /// menos lápides. Passar de [`MAX_ENTRIES`] vivos é só por abuso, e aí
    /// ficam o Geral e os mais antigos.
    fn prune(&mut self) {
        let mut live = self.live_by_age();
        live.sort_by_key(|(id, _)| id.as_str() != GENERAL_ID);
        let room = MAX_TOMBSTONES.min(MAX_ENTRIES.saturating_sub(live.len()));
        let mut excess: Vec<String> = live
            .into_iter()
            .skip(MAX_ENTRIES)
            .map(|(id, _)| id.clone())
            .collect();
        let mut tombstones: Vec<(&Stamp, &String)> = self
            .channels
            .iter()
            .filter(|(_, c)| c.deleted.value)
            .map(|(id, c)| (&c.deleted.stamp, id))
            .collect();
        tombstones.sort_unstable_by(|a, b| b.cmp(a));
        excess.extend(tombstones.into_iter().skip(room).map(|(_, id)| id.clone()));
        for id in excess {
            self.channels.remove(&id);
        }
    }
}

/// O último horário aceito: depois disso é relógio errado.
pub(crate) fn latest(now_ms: u64) -> u64 {
    now_ms.saturating_add(MAX_CLOCK_SKEW_MS)
}

/// Um nome que veio de fora. O que nunca foi mudado por alguém volta pro valor
/// de fábrica.
fn clean_name(name: Lww<String>, unset: &str) -> Lww<String> {
    if name.stamp.is_zero() || !valid_author(&name.stamp.by) {
        return Lww::unset(unset.to_owned());
    }
    Lww::new(names::fit(&name.value), name.stamp)
}

pub(crate) fn valid_author(by: &str) -> bool {
    by.is_empty() || valid_id(by)
}

/// Se o texto pode ser o id de um canal, deste grupo ou não.
pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Relógio dos testes: bem depois de todos os carimbos usados.
    const NOW: u64 = 1_000;

    fn at(ms: u64, by: &str) -> Stamp {
        Stamp::new(ms, by)
    }

    fn names(state: &GroupState) -> Vec<String> {
        state.views().into_iter().map(|c| c.name).collect()
    }

    #[test]
    fn grupo_novo_tem_so_o_geral() {
        let state = GroupState::default();
        assert_eq!(names(&state), ["Geral"]);
        assert!(state.is_live(GENERAL_ID));
    }

    #[test]
    fn canal_criado_chega_no_outro_pc() {
        let mut ana = GroupState::default();
        let mut beto = GroupState::default();
        ana.create("Jogatina", at(10, "ana")).unwrap();
        assert!(beto.merge(&ana, NOW));
        assert_eq!(names(&beto), ["Geral", "Jogatina"]);
        // Fundir de novo não muda nada.
        assert!(!beto.merge(&ana, NOW));
    }

    #[test]
    fn renomear_vale_o_mais_recente_dos_dois_lados() {
        let mut ana = GroupState::default();
        let id = ana.create("Jogos", at(10, "ana")).unwrap();
        let mut beto = ana.clone();
        ana.rename(&id, "Jogatina", at(20, "ana")).unwrap();
        beto.rename(&id, "Joguinhos", at(30, "beto")).unwrap();
        ana.merge(&beto, NOW);
        beto.merge(&ana, NOW);
        assert_eq!(ana, beto);
        assert_eq!(names(&ana), ["Geral", "Joguinhos"]);
    }

    #[test]
    fn canal_apagado_nao_volta_com_copia_velha() {
        let mut ana = GroupState::default();
        let id = ana.create("Estudos", at(10, "ana")).unwrap();
        // O Beto viu o canal e depois ficou offline.
        let beto_velho = ana.clone();
        ana.delete(&id, at(20, "ana")).unwrap();
        // O Beto volta com a cópia velha: o canal continua apagado.
        ana.merge(&beto_velho, NOW);
        assert_eq!(names(&ana), ["Geral"]);
        let mut beto = beto_velho;
        beto.merge(&ana, NOW);
        assert_eq!(names(&beto), ["Geral"]);
    }

    #[test]
    fn geral_nao_pode_ser_apagado() {
        let mut state = GroupState::default();
        assert!(state.delete(GENERAL_ID, at(1, "ana")).is_err());
        // Nem por uma mensagem forjada.
        let mut forged = state.clone();
        forged.channels.get_mut(GENERAL_ID).unwrap().deleted = Lww::new(true, at(99, "x"));
        state.merge(&forged, NOW);
        assert!(state.is_live(GENERAL_ID));
    }

    #[test]
    fn nome_do_grupo_tambem_converge() {
        let mut ana = GroupState::default();
        let mut beto = GroupState::default();
        ana.rename_group("Os Jambos", at(5, "ana")).unwrap();
        beto.merge(&ana, NOW);
        assert_eq!(beto.name.value, "Os Jambos");
    }

    #[test]
    fn carimbo_do_futuro_e_ignorado() {
        let mut ana = GroupState::default();
        let id = ana.create("Jogatina", at(10, "ana")).unwrap();
        let mut beto = ana.clone();
        // Relógio do Beto 1 hora adiantado: a mudança dele não vale.
        beto.rename(&id, "Do futuro", at(NOW + 60 * 60 * 1000, "beto"))
            .unwrap();
        assert!(!ana.merge(&beto, NOW));
        // E a Ana continua podendo renomear.
        ana.rename(&id, "Joguinhos", at(20, "ana")).unwrap();
        assert_eq!(names(&ana), ["Geral", "Joguinhos"]);
        // Um pouco adiantado (dentro da folga) ainda vale.
        let mut beto = ana.clone();
        beto.rename(&id, "Quase agora", at(NOW + 60_000, "beto"))
            .unwrap();
        assert!(ana.merge(&beto, NOW));
    }

    #[test]
    fn nome_vazio_ou_comprido_e_recusado() {
        let mut state = GroupState::default();
        assert!(state.create("   ", at(1, "ana")).is_err());
        assert!(state.create(&"a".repeat(40), at(1, "ana")).is_err());
        let id = state.create("  Só   de boa ", at(1, "ana")).unwrap();
        assert_eq!(state.views().last().unwrap().id, id);
        assert_eq!(names(&state), ["Geral", "Só de boa"]);
    }

    /// Entrega o estado de um PC pro outro, limpo como em `wire::open`.
    fn deliver(from: &GroupState, to: &mut GroupState, now: u64) -> bool {
        to.merge(&from.clone().clean(), now)
    }

    /// Troca os estados entre todos até ninguém mudar.
    fn gossip_until_quiet(pcs: &mut [GroupState], now: u64) {
        for _ in 0..10 {
            let before = pcs.to_vec();
            for from in 0..pcs.len() {
                for to in 0..pcs.len() {
                    let state = pcs[from].clone();
                    deliver(&state, &mut pcs[to], now);
                }
            }
            if before == pcs {
                return;
            }
        }
        panic!("os PCs não pararam de mudar");
    }

    /// Cria e apaga `count` canais, a partir do horário `start`.
    fn churn(state: &mut GroupState, start: u64, count: u64, by: &str) {
        for n in 0..count {
            let id = state.create("Passageiro", at(start + n, by)).unwrap();
            state.delete(&id, at(start + n, by)).unwrap();
        }
    }

    /// Como a 0.1.1 funde, pra conferir a convivência com ela.
    fn merge_0_1_1(mine: &mut GroupState, theirs: &GroupState, now: u64) {
        fn lww<T: Clone>(mine: &mut Lww<T>, theirs: &Lww<T>, limit: u64) {
            if theirs.stamp.at_ms <= limit && theirs.stamp > mine.stamp {
                *mine = theirs.clone();
            }
        }
        let limit = now + MAX_CLOCK_SKEW_MS;
        lww(&mut mine.name, &theirs.name, limit);
        for (id, channel) in theirs.channels.iter().filter(|(id, _)| valid_id(id)) {
            if let Some(known) = mine.channels.get_mut(id) {
                lww(&mut known.name, &channel.name, limit);
                lww(&mut known.deleted, &channel.deleted, limit);
            } else if channel.name.stamp.at_ms <= limit
                && channel.deleted.stamp.at_ms <= limit
                && mine.channels.len() < 96
            {
                mine.channels.insert(id.clone(), channel.clone());
            }
        }
    }

    fn assert_fits(state: &GroupState) {
        assert!(state.channels.len() <= MAX_ENTRIES);
        let dead = state.channels.len() - state.live().count();
        assert!(dead <= MAX_TOMBSTONES);
    }

    const DAY: u64 = 24 * 60 * 60 * 1000;
    /// Horários com o mesmo número de casas, como os de verdade.
    const T: u64 = 1_766_000_000_000;

    #[test]
    fn canal_novo_chega_depois_de_centenas_de_apagados() {
        let mut ana = GroupState::default();
        let mut beto = GroupState::default();
        let velho = ana.create("O primeiro", at(T, "ana")).unwrap();
        for round in 1..=10 {
            churn(&mut ana, T + round * DAY, 60, "ana");
            deliver(&ana, &mut beto, T + round * DAY);
            assert_fits(&beto);
        }
        let now = T + 11 * DAY;
        let novo = ana.create("Novo", at(now, "ana")).unwrap();
        assert!(deliver(&ana, &mut beto, now));
        assert!(beto.is_live(&novo) && beto.is_live(&velho));
        assert_eq!(ana, beto);
        // Quem entra agora recebe tudo, também na 0.1.1.
        let mut caio = GroupState::default();
        deliver(&ana, &mut caio, now);
        assert_eq!(caio, ana);
        let mut antigo = GroupState::default();
        merge_0_1_1(&mut antigo, &ana, now);
        assert_eq!(names(&antigo), ["Geral", "O primeiro", "Novo"]);
    }

    #[test]
    fn lapide_que_ja_saiu_daqui_nao_fica_indo_e_voltando() {
        // O Beto, na 0.1.1, guarda 95 apagados; a Ana só os mais recentes.
        let mut beto = GroupState::default();
        let mut ana = GroupState::default();
        for n in 0..95 {
            let id = beto.create("Velho", at(T + n, "beto")).unwrap();
            beto.channels.get_mut(&id).unwrap().deleted = Lww::new(true, at(T + n, "beto"));
        }
        let id = ana.create("Vivo", at(T + 500, "ana")).unwrap();
        churn(&mut ana, T + DAY, 30, "ana");
        deliver(&beto, &mut ana, T + 2 * DAY);
        let settled = ana.clone();
        for _ in 0..5 {
            merge_0_1_1(&mut beto, &ana, T + 2 * DAY);
            assert!(!deliver(&beto, &mut ana, T + 2 * DAY));
            assert_eq!(ana, settled);
        }
        assert!(ana.is_live(&id));
        assert_fits(&ana);
    }

    #[test]
    fn uma_enxurrada_de_canais_inventados_nao_tira_os_de_verdade() {
        let mut mine = GroupState::default();
        let real = mine.create("Jogatina", at(T, "ana")).unwrap();
        // Mais antigos que tudo, e com ids que vêm antes de "geral".
        let mut flood = GroupState::default();
        for n in 0..MAX_ENTRIES {
            let name = Lww::new("x".to_owned(), at(1, "zzz"));
            let mut fake = Channel::live(name, Stamp::default());
            fake.created_ms = 0;
            flood.channels.insert(format!("{n:02}"), fake);
        }
        let flood = flood.clean();
        for _ in 0..3 {
            mine.merge(&flood, T + DAY);
            assert!(mine.is_live(GENERAL_ID) && mine.is_live(&real));
            assert_fits(&mine);
        }
        // Quem chega agora também fica com o Geral, venha o que vier.
        let mut new = GroupState::default();
        new.merge(&flood, T + DAY);
        assert!(new.is_live(GENERAL_ID));
        // E o que já estava guardado com canais demais não perde o Geral no corte.
        let mut full = flood;
        full.prune();
        assert!(full.is_live(GENERAL_ID));
        assert_fits(&full);
    }

    #[test]
    fn canal_vivo_nunca_perde_lugar_pra_lapide() {
        // Três PCs offline, cada um com o máximo de canais, se juntam.
        let mut pcs: Vec<GroupState> = Vec::new();
        for (n, by) in ["ana", "beto", "caio"].into_iter().enumerate() {
            let mut pc = GroupState::default();
            churn(&mut pc, T + n as u64 * DAY, 64, by);
            for n in 1..MAX_CHANNELS as u64 {
                pc.create("Vivo", at(T + 9 * DAY + n, by)).unwrap();
            }
            assert!(pc.create("Demais", at(T, by)).is_err());
            assert_fits(&pc);
            pcs.push(pc);
        }
        gossip_until_quiet(&mut pcs, T + 10 * DAY);
        for pc in &pcs {
            assert_eq!(*pc, pcs[0]);
            assert_eq!(pc.live().count(), 3 * (MAX_CHANNELS - 1) + 1);
            assert_eq!(pc.channels.len(), MAX_ENTRIES);
        }
        // E a 0.1.1 que chega agora também vê todos.
        let mut antigo = GroupState::default();
        merge_0_1_1(&mut antigo, &pcs[0], T + 10 * DAY);
        assert_eq!(antigo.views(), pcs[0].views());
    }

    #[test]
    fn relogio_adiantado_e_depois_certo_nao_deixa_rastro() {
        let mut ana = GroupState::default();
        let mut beto = GroupState::default();
        let id = ana.create("Jogos", at(T, "ana")).unwrap();
        deliver(&ana, &mut beto, T);
        // O Beto, um ano na frente, mexe em tudo. Ninguém aceita.
        let wrong = T + 365 * DAY;
        beto.rename(&id, "Do Beto", at(wrong, "beto")).unwrap();
        beto.rename_group("Grupo do Beto", at(wrong, "beto"))
            .unwrap();
        let novo = beto.create("Criado", at(wrong, "beto")).unwrap();
        let sumiu = beto.create("Apagado", at(wrong + 1, "beto")).unwrap();
        beto.delete(&sumiu, at(wrong, "beto")).unwrap();
        let before = ana.clone();
        deliver(&beto, &mut ana, T + DAY);
        assert_eq!(ana, before);

        // Acertou a hora: os dois ficam iguais, com as mudanças dele.
        beto.settle(T + DAY);
        let mut pcs = [ana, beto];
        gossip_until_quiet(&mut pcs, T + DAY);
        let [mut ana, mut beto] = pcs;
        assert_eq!(ana, beto);
        assert_eq!(ana.name.value, "Grupo do Beto");
        assert_eq!(names(&ana), ["Geral", "Do Beto", "Criado"]);
        assert_eq!(ana.channels[&novo].created_ms, T + DAY);
        // E daí em diante as mudanças de todos valem.
        ana.rename(&id, "Da Ana", at(T + 2 * DAY, "ana")).unwrap();
        deliver(&ana, &mut beto, T + 2 * DAY);
        assert_eq!(ana, beto);
        // Apagar e criar dezenas depois disso também não some com nada.
        churn(&mut ana, T + 3 * DAY, 200, "ana");
        let depois = beto.create("Depois", at(T + 4 * DAY, "beto")).unwrap();
        let mut pcs = [ana, beto];
        gossip_until_quiet(&mut pcs, T + 4 * DAY);
        assert_eq!(pcs[0], pcs[1]);
        assert!(pcs[0].is_live(&depois) && pcs[0].is_live(&novo));
    }

    #[test]
    fn canal_recebido_com_criacao_no_futuro_nao_faz_estrago() {
        // Uma 0.1.1 repassa um canal com a data de criação absurda.
        let mut ana = GroupState::default();
        let mut beto = GroupState::default();
        let vivo = ana.create("Jogatina", at(T, "ana")).unwrap();
        let mut estranho = GroupState::default();
        let id = estranho.create("Estranho", at(T, "x")).unwrap();
        estranho.channels.get_mut(&id).unwrap().created_ms = u64::MAX;
        deliver(&estranho, &mut ana, T);
        deliver(&estranho, &mut beto, T + DAY);
        let mut pcs = [ana, beto];
        gossip_until_quiet(&mut pcs, T + 2 * DAY);
        let [mut ana, beto] = pcs;
        assert_eq!(ana, beto);
        assert!(ana.is_live(&vivo) && ana.is_live(&id));
        ana.delete(&id, at(T + 2 * DAY, "ana")).unwrap();
        churn(&mut ana, T + 3 * DAY, 200, "ana");
        let mut pcs = [ana, beto];
        gossip_until_quiet(&mut pcs, T + 4 * DAY);
        assert_eq!(pcs[0], pcs[1]);
        assert!(pcs[0].is_live(&vivo));
        // Uma lápide do futuro é ignorada até a hora dela.
        let mut forged = pcs[0].clone();
        forged
            .channels
            .insert(vivo.clone(), Channel::tombstone(at(T + 365 * DAY, "x")));
        assert!(!deliver(&forged, &mut pcs[0], T + 5 * DAY));
    }

    #[test]
    fn a_0_1_1_com_o_relogio_atrasado_nao_some_com_canal_vivo() {
        for late in [0, 10, 30, 60, 90] {
            let mut ana = GroupState::default();
            let vivo = ana.create("Jogatina", at(T, "ana")).unwrap();
            for day in 1..=200 {
                churn(&mut ana, T + day * DAY, 1, "ana");
            }
            let now = T + 201 * DAY;
            ana.rename(&vivo, "Jogatina 2", at(now - 1_000, "ana"))
                .unwrap();
            let mut duda = GroupState::default();
            merge_0_1_1(&mut duda, &ana, now - late * DAY);
            let before = ana.clone();
            deliver(&duda, &mut ana, now);
            assert_eq!(ana, before, "{late} dias de atraso");
        }
    }

    #[test]
    fn mudar_com_o_relogio_atrasado_vale_por_cima_do_que_se_ve() {
        let mut ana = GroupState::default();
        let id = ana.create("Jogos", at(500, "ana")).unwrap();
        ana.rename_group("Grupo", at(500, "ana")).unwrap();
        let mut beto = ana.clone();
        // O relógio do Beto está atrás da última mudança.
        beto.rename(&id, "Do Beto", at(100, "beto")).unwrap();
        beto.rename_group("Do Beto", at(100, "beto")).unwrap();
        deliver(&beto, &mut ana, NOW);
        deliver(&ana, &mut beto, NOW);
        assert_eq!(ana, beto);
        assert_eq!(names(&ana), ["Geral", "Do Beto"]);
        assert_eq!(ana.name.value, "Do Beto");
        // Apagar também, inclusive pra 0.1.1, que compara o horário.
        let mut antigo = ana.clone();
        beto.delete(&id, at(100, "beto")).unwrap();
        deliver(&beto, &mut ana, NOW);
        merge_0_1_1(&mut antigo, &beto, NOW);
        assert_eq!(names(&ana), ["Geral"]);
        assert_eq!(names(&antigo), ["Geral"]);
    }

    #[test]
    fn apagar_ganha_de_uma_mudanca_mais_recente() {
        let mut ana = GroupState::default();
        let id = ana.create("Jogatina", at(100, "ana")).unwrap();
        let mut beto = ana.clone();
        beto.delete(&id, at(200, "beto")).unwrap();
        ana.rename(&id, "Outro nome", at(900, "ana")).unwrap();
        let mut pcs = [ana, beto];
        gossip_until_quiet(&mut pcs, NOW);
        assert_eq!(pcs[0], pcs[1]);
        assert!(!pcs[0].is_live(&id));
    }

    #[test]
    fn nome_da_rede_e_limpo_tambem_em_canal_que_ja_existe() {
        let mut ana = GroupState::default();
        let id = ana.create("Jogatina", at(10, "ana")).unwrap();
        let mut beto = ana.clone();
        let mut forged = ana.clone();
        let sujo = format!("  Nome\n {}", "é".repeat(10_000));
        forged.name = Lww::new(sujo.clone(), at(20, "x"));
        for id in [id.as_str(), GENERAL_ID] {
            forged.channels.get_mut(id).unwrap().name = Lww::new(sujo.clone(), at(20, "x"));
        }
        // Um recebe do autor, o outro de quem já limpou: ficam iguais.
        deliver(&forged, &mut ana, NOW);
        deliver(&ana, &mut beto, NOW);
        assert_eq!(ana, beto);
        deliver(&forged, &mut beto, NOW);
        assert_eq!(ana, beto);
        let limpo = format!("Nome {}", "é".repeat(27));
        assert_eq!(names(&ana), [limpo.as_str(), limpo.as_str()]);
        assert_eq!(ana.name.value, limpo);
    }

    #[test]
    fn ids_e_autores_que_nao_existem_ficam_de_fora() {
        let mut ana = GroupState::default();
        let mut forged = GroupState::default();
        for id in ["", "c5-<b>", "c 5", &"a".repeat(MAX_ID_LEN + 1)] {
            let canal = Channel::live(Lww::unset("x".into()), at(5, "x"));
            forged.channels.insert(id.to_owned(), canal);
        }
        let autor = "z".repeat(MAX_ID_LEN + 1);
        forged.name = Lww::new("Invasão".into(), at(900, &autor));
        assert!(!deliver(&forged, &mut ana, NOW));
        assert_eq!(ana, GroupState::default());
    }

    #[test]
    fn mesmo_carimbo_com_valores_diferentes_converge() {
        let mut ana = GroupState::default();
        let mut beto = GroupState::default();
        ana.rename_group("Um", at(10, "x")).unwrap();
        beto.rename_group("Dois", at(10, "x")).unwrap();
        let mut pcs = [ana, beto];
        gossip_until_quiet(&mut pcs, NOW);
        assert_eq!(pcs[0], pcs[1]);
    }

    #[test]
    fn o_maior_estado_possivel_cabe_numa_mensagem() {
        let by = "z".repeat(MAX_ID_LEN);
        let huge = at(u64::MAX, &by);
        let name = Lww::new("🎮".repeat(names::MAX_NAME_CHARS), huge.clone());
        let mut forged = GroupState {
            name: name.clone(),
            channels: BTreeMap::new(),
        };
        for n in 0..300 {
            let id = format!("{n:064}");
            let canal = Channel::live(name.clone(), huge.clone());
            forged.channels.insert(id, canal);
        }
        let mut state = GroupState::default();
        state.merge(&forged.clean(), u64::MAX);
        assert_eq!(state.live().count(), MAX_ENTRIES);
        let key = iroh::SecretKey::from_bytes(&[7; 32]);
        let bytes = crate::wire::seal(&key, &crate::wire::Message::Group(state)).unwrap();
        // O gossip gasta uns 40 bytes por cima.
        assert!(
            bytes.len() + 100 < config::MAX_GOSSIP_MESSAGE_BYTES,
            "{} bytes",
            bytes.len()
        );
    }

    /// Números "ao acaso" que se repetem em toda execução.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % sides as u64) as usize
        }
    }

    #[test]
    fn mudancas_embaralhadas_sempre_convergem() {
        let people = ["ana", "beto", "caio", "duda"];
        // Com poucas mudanças nenhuma lápide sai; com muitas, sai.
        for (seed, steps) in (1..=12).flat_map(|seed| [(seed, 180), (seed, 900)]) {
            let mut dice = Dice(seed * 0x9e37_79b9);
            let mut pcs = vec![GroupState::default(); people.len()];
            let mut deleted: Vec<String> = Vec::new();
            let mut all: Vec<String> = Vec::new();
            for step in 0..steps {
                let who = dice.roll(people.len());
                // Cada relógio anda um pouco diferente, e o da Duda passa a
                // primeira metade um ano na frente.
                // Nunca o mesmo milésimo duas vezes: ninguém cria dois canais nele.
                let mut now = T + (step * 10 + dice.roll(40) as u64) * 1_000 + step;
                if who == 3 && step < steps / 2 {
                    now += 365 * DAY;
                }
                if step == steps / 2 {
                    pcs[3].settle(now);
                }
                let stamp = at(now, people[who]);
                let live: Vec<String> = pcs[who]
                    .views()
                    .into_iter()
                    .map(|c| c.id)
                    .filter(|id| id != GENERAL_ID)
                    .collect();
                match dice.roll(10) {
                    0..=3 => {
                        if let Ok(id) = pcs[who].create(&format!("Canal {step}"), stamp) {
                            all.push(id);
                        }
                    }
                    4..=6 if !live.is_empty() => {
                        let id = live[dice.roll(live.len())].clone();
                        pcs[who].delete(&id, stamp).unwrap();
                        deleted.push(id);
                    }
                    7 if !live.is_empty() => {
                        let id = &live[dice.roll(live.len())];
                        pcs[who].rename(id, &format!("N {step}"), stamp).unwrap();
                    }
                    _ => {
                        let state = pcs[dice.roll(people.len())].clone();
                        deliver(&state, &mut pcs[who], now);
                    }
                }
            }
            gossip_until_quiet(&mut pcs, T + DAY);
            for pc in &pcs {
                assert_eq!(*pc, pcs[0], "semente {seed}");
                assert_fits(pc);
            }
            for id in all.iter().filter(|id| !deleted.contains(id)) {
                assert!(pcs[0].is_live(id), "semente {seed}: {id} se perdeu");
            }
            // Se tudo coube, nenhuma lápide saiu e nada apagado pode voltar.
            if deleted.len() <= MAX_TOMBSTONES && all.len() < MAX_ENTRIES {
                for id in &deleted {
                    assert!(!pcs[0].is_live(id), "semente {seed}: {id} voltou");
                }
            }
        }
    }
}
