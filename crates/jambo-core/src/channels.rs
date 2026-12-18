//! Nome do grupo e canais de voz, criados e renomeados pela galera.
//!
//! Não existe servidor pra guardar a lista oficial, então cada PC guarda a
//! sua cópia e elas convergem sozinhas: toda mudança leva um carimbo
//! ([`Stamp`]: horário e autor) e, quando duas cópias discordam, vale a
//! mudança mais recente. Isso é um "registro de última escrita" por campo.
//!
//! - Canal apagado não some da lista: vira uma lápide (`deleted = true`).
//!   Assim quem estava offline e volta com a cópia velha não ressuscita o
//!   canal, porque a lápide é mais recente que o canal velho.
//! - Cada canal tem um id fixo; renomear muda só o nome, então quem está
//!   dentro continua dentro.
//! - O canal Geral (`GENERAL_ID`) sempre existe e não pode ser apagado.
//! - Mudança com carimbo muito à frente do nosso relógio (mais que
//!   [`MAX_CLOCK_SKEW_MS`]) é ignorada. Sem isso, um PC com o relógio no
//!   futuro faria a mudança dele ganhar pra sempre.
//!
//! O estado inteiro é pequeno (alguns canais), então ele vai inteiro no
//! gossip de tempos em tempos, e cada PC funde o que recebe com o que tem.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    config::{self, MAX_CLOCK_SKEW_MS},
    error::{CoreError, Result},
    views::ChannelView,
};

/// Id do canal que todo grupo tem desde o começo.
pub const GENERAL_ID: &str = "geral";

/// Tamanho máximo do nome de um canal ou do grupo.
pub const MAX_NAME_CHARS: usize = 32;

/// Máximo de canais vivos no grupo.
pub const MAX_CHANNELS: usize = 24;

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
}

/// Um valor com o carimbo da última mudança.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lww<T> {
    pub value: T,
    pub stamp: Stamp,
}

impl<T: Clone + PartialEq> Lww<T> {
    fn new(value: T, stamp: Stamp) -> Self {
        Self { value, stamp }
    }

    /// Fica com o mais recente, ignorando carimbos depois de `limit_ms`.
    /// Devolve `true` se o valor mudou.
    fn merge(&mut self, other: &Lww<T>, limit_ms: u64) -> bool {
        if other.stamp.at_ms <= limit_ms && other.stamp > self.stamp {
            let changed = other.value != self.value;
            *self = other.clone();
            changed
        } else {
            false
        }
    }
}

/// Um canal de voz.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub name: Lww<String>,
    pub deleted: Lww<bool>,
    /// Ordem na lista: quando foi criado.
    pub created_ms: u64,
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
        let zero = Stamp::default();
        let mut channels = BTreeMap::new();
        channels.insert(
            GENERAL_ID.to_owned(),
            Channel {
                name: Lww::new("Geral".to_owned(), zero.clone()),
                deleted: Lww::new(false, zero.clone()),
                created_ms: 0,
            },
        );
        Self {
            name: Lww::new(config::group_name().to_owned(), zero),
            channels,
        }
    }
}

impl GroupState {
    /// Funde o estado que chegou de outro PC, com `now_ms` sendo o nosso
    /// relógio. Devolve `true` se algo visível mudou.
    pub fn merge(&mut self, other: &GroupState, now_ms: u64) -> bool {
        let limit = now_ms.saturating_add(MAX_CLOCK_SKEW_MS);
        let mut changed = self.name.merge(&other.name, limit);
        for (id, theirs) in &other.channels {
            if !valid_id(id) {
                continue;
            }
            match self.channels.get_mut(id) {
                Some(mine) => {
                    changed |= mine.name.merge(&theirs.name, limit);
                    changed |= mine.deleted.merge(&theirs.deleted, limit);
                }
                None => {
                    if theirs.name.stamp.at_ms > limit || theirs.deleted.stamp.at_ms > limit {
                        continue;
                    }
                    if self.channels.len() >= MAX_CHANNELS * 4 {
                        continue;
                    }
                    let mut channel = theirs.clone();
                    channel.name.value =
                        clean_name(&channel.name.value).unwrap_or_else(|_| "Canal".to_owned());
                    changed |= !channel.deleted.value;
                    self.channels.insert(id.clone(), channel);
                }
            }
        }
        // O Geral nunca fica apagado, mesmo que alguém mande isso.
        if let Some(general) = self.channels.get_mut(GENERAL_ID) {
            general.deleted.value = false;
        }
        changed
    }

    /// Cria um canal e devolve o id dele.
    pub fn create(&mut self, name: &str, stamp: Stamp) -> Result<String> {
        let name = clean_name(name)?;
        if self.live().count() >= MAX_CHANNELS {
            return Err(CoreError::TooManyChannels { max: MAX_CHANNELS });
        }
        let id = format!("c{}-{}", stamp.at_ms, &stamp.by[..stamp.by.len().min(6)]);
        self.channels.insert(
            id.clone(),
            Channel {
                name: Lww::new(name, stamp.clone()),
                deleted: Lww::new(false, stamp.clone()),
                created_ms: stamp.at_ms,
            },
        );
        Ok(id)
    }

    /// Troca o nome de um canal.
    pub fn rename(&mut self, id: &str, name: &str, stamp: Stamp) -> Result<()> {
        let name = clean_name(name)?;
        let channel = self
            .channels
            .get_mut(id)
            .filter(|c| !c.deleted.value)
            .ok_or_else(|| CoreError::UnknownChannel(id.to_owned()))?;
        channel.name = Lww::new(name, stamp);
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
        channel.deleted = Lww::new(true, stamp);
        Ok(())
    }

    /// Troca o nome do grupo.
    pub fn rename_group(&mut self, name: &str, stamp: Stamp) -> Result<()> {
        self.name = Lww::new(clean_name(name)?, stamp);
        Ok(())
    }

    /// Confere se o canal existe e não foi apagado.
    pub fn is_live(&self, id: &str) -> bool {
        self.channels.get(id).is_some_and(|c| !c.deleted.value)
    }

    /// Os canais vivos, na ordem em que foram criados.
    pub fn views(&self) -> Vec<ChannelView> {
        let mut live: Vec<(&String, &Channel)> = self.live().collect();
        live.sort_by(|a, b| a.1.created_ms.cmp(&b.1.created_ms).then(a.0.cmp(b.0)));
        live.into_iter()
            .map(|(id, c)| ChannelView {
                id: id.clone(),
                name: c.name.value.clone(),
            })
            .collect()
    }

    fn live(&self) -> impl Iterator<Item = (&String, &Channel)> {
        self.channels.iter().filter(|(_, c)| !c.deleted.value)
    }
}

/// Tira espaços das pontas e confere o tamanho.
fn clean_name(name: &str) -> Result<String> {
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(CoreError::EmptyName);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(CoreError::NameTooLong {
            max: MAX_NAME_CHARS,
        });
    }
    Ok(name)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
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
}
