//! Os sons de entrada e saída do grupo: um par só, igual pra todos.
//!
//! Qualquer pessoa troca, como o nome do grupo, e vale a última troca. O que viaja sempre é
//! só a escolha (a marca do som e quem escolheu); o som em si vai em pedaços pra quem não o
//! tem, e qualquer um que o tenha manda.
//!
//! O pacote de um som é um número de versão e os pacotes de Opus, cada um com o tamanho
//! antes. Aqui só se confere o formato: quem toca é o `jambo-media`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{
    blob::Blob,
    channels::{latest, valid_author, Lww, Stamp},
    config::MAX_MEMBERS,
    parts::{self, Key, Kind, Need},
    wire,
};

/// Tamanho máximo do pacote de um som.
pub const MAX_BYTES: usize = 32 * 1024;

/// Máximo de pacotes de 20 ms: 3 segundos.
pub const MAX_PACKETS: usize = 150;

/// Quanto um som pode durar, em segundos.
pub const MAX_SECS: u32 = 3;

/// O maior pacote de Opus aceito.
const MAX_PACKET_BYTES: usize = 1_000;

const VERSION: u8 = 1;

/// Qual dos dois sons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Which {
    Enter,
    Leave,
}

impl Which {
    pub const ALL: [Self; 2] = [Self::Enter, Self::Leave];

    pub(crate) fn kind(self) -> Kind {
        match self {
            Self::Enter => Kind::Enter,
            Self::Leave => Kind::Leave,
        }
    }

    pub(crate) fn of(kind: Kind) -> Option<Self> {
        Self::ALL.into_iter().find(|which| which.kind() == kind)
    }
}

/// Junta os pacotes de Opus. `None` se os amigos não aceitariam.
pub fn pack<'a>(packets: impl IntoIterator<Item = &'a [u8]>) -> Option<Blob> {
    let mut out = vec![VERSION];
    for packet in packets {
        out.extend(u16::try_from(packet.len()).ok()?.to_le_bytes());
        out.extend(packet);
    }
    self::packets(&out).is_some().then(|| out.into())
}

/// Os pacotes de Opus de um som. `None` se ele passa dos limites.
pub fn packets(pack: &[u8]) -> Option<Vec<&[u8]>> {
    if pack.len() > MAX_BYTES {
        return None;
    }
    let (version, mut rest) = pack.split_first()?;
    if *version != VERSION {
        return None;
    }
    let mut out = Vec::new();
    while !rest.is_empty() {
        let (len, after) = rest.split_first_chunk::<2>()?;
        let len = usize::from(u16::from_le_bytes(*len));
        if len == 0 || len > MAX_PACKET_BYTES {
            return None;
        }
        let (packet, after) = after.split_at_checked(len)?;
        out.push(packet);
        rest = after;
    }
    (1..=MAX_PACKETS).contains(&out.len()).then_some(out)
}

/// Um dos dois sons, como aparece em Ajustes.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundPick {
    /// O id de quem escolheu.
    pub by: String,
    /// `None` enquanto não chegou de um amigo. Até lá toca o padrão.
    pub data: Option<Blob>,
}

/// Os sons do grupo. `None` é o padrão do app.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoundsView {
    pub enter: Option<SoundPick>,
    pub leave: Option<SoundPick>,
}

/// Uma escolha: a marca do som, ou zero pro padrão.
pub(crate) type Pick = Lww<u32>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Slot {
    pick: Pick,
    #[serde(default)]
    data: Option<Blob>,
    /// Quem diz ter o som escolhido.
    #[serde(skip)]
    holders: BTreeSet<[u8; 32]>,
}

impl Default for Slot {
    fn default() -> Self {
        Self {
            pick: Pick::unset(0),
            data: None,
            holders: BTreeSet::new(),
        }
    }
}

impl Slot {
    fn has_it(&self) -> bool {
        self.pick.value != 0 && self.data.is_some()
    }

    fn put(&mut self, pick: Pick, data: Option<Blob>) {
        if self.pick.value != pick.value {
            self.holders.clear();
            self.data = data;
        }
        self.pick = pick;
    }
}

/// O que este PC sabe dos sons do grupo. Vai assim pro disco.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GroupSounds {
    enter: Slot,
    leave: Slot,
}

impl GroupSounds {
    fn slot(&self, which: Which) -> &Slot {
        match which {
            Which::Enter => &self.enter,
            Which::Leave => &self.leave,
        }
    }

    fn slot_mut(&mut self, which: Which) -> &mut Slot {
        match which {
            Which::Enter => &mut self.enter,
            Which::Leave => &mut self.leave,
        }
    }

    /// Tira o que não vale de um estado que veio do disco.
    pub(crate) fn clean(mut self) -> Self {
        for which in Which::ALL {
            let slot = self.slot_mut(which);
            let good =
                |data: &Blob| parts::mark(data) == slot.pick.value && packets(data).is_some();
            if !slot.data.as_ref().is_some_and(good) {
                slot.data = None;
            }
        }
        self
    }

    /// Ninguém mexeu ainda: não há o que contar aos amigos.
    pub(crate) fn untouched(&self) -> bool {
        Which::ALL
            .into_iter()
            .all(|which| self.slot(which).pick.stamp.is_zero())
    }

    /// Troca um som aqui. O pacote já foi conferido.
    pub(crate) fn set(&mut self, which: Which, data: Option<Blob>, stamp: Stamp) {
        let slot = self.slot_mut(which);
        let mark = data.as_deref().map_or(0, parts::mark);
        let stamp = stamp.after(&slot.pick.stamp);
        slot.put(Pick::new(mark, stamp), data);
    }

    /// O que contar aos amigos.
    pub(crate) fn tell(&self, seq: u64) -> wire::GroupSounds {
        let pick = |slot: &Slot| (slot.pick.clone(), slot.has_it());
        wire::GroupSounds {
            seq,
            enter: pick(&self.enter),
            leave: pick(&self.leave),
        }
    }

    /// Funde o que um amigo contou. Devolve se algo mudou.
    pub(crate) fn hear(&mut self, from: [u8; 32], theirs: &wire::GroupSounds, now_ms: u64) -> bool {
        let mut changed = false;
        for which in Which::ALL {
            let (pick, has_it) = match which {
                Which::Enter => &theirs.enter,
                Which::Leave => &theirs.leave,
            };
            let slot = self.slot_mut(which);
            if valid_author(&pick.stamp.by) {
                let mut best = slot.pick.clone();
                best.merge(pick, latest(now_ms));
                if best != slot.pick {
                    changed = true;
                    slot.put(best, None);
                }
            }
            if *has_it && pick.value == slot.pick.value {
                if slot.holders.len() < MAX_MEMBERS {
                    slot.holders.insert(from);
                }
            } else {
                slot.holders.remove(&from);
            }
        }
        changed
    }

    /// O mesmo do [`GroupState::settle`](crate::channels::GroupState::settle).
    pub(crate) fn settle(&mut self, now_ms: u64) -> bool {
        let mut changed = false;
        for which in Which::ALL {
            let at_ms = &mut self.slot_mut(which).pick.stamp.at_ms;
            if *at_ms > latest(now_ms) {
                (*at_ms, changed) = (now_ms, true);
            }
        }
        changed
    }

    /// Os sons escolhidos que faltam aqui e que alguém tem.
    pub(crate) fn needs(&self) -> impl Iterator<Item = Need> + '_ {
        Which::ALL.into_iter().filter_map(|which| {
            let slot = self.slot(which);
            let missing = slot.pick.value != 0 && slot.data.is_none();
            (missing && !slot.holders.is_empty()).then(|| Need {
                key: Key {
                    kind: which.kind(),
                    mark: slot.pick.value,
                },
                holders: slot.holders.iter().copied().collect(),
            })
        })
    }

    pub(crate) fn wants(&self, key: Key) -> bool {
        Which::of(key.kind).is_some_and(|which| {
            let slot = self.slot(which);
            slot.pick.value == key.mark && slot.data.is_none()
        })
    }

    /// Guarda um som que chegou inteiro. Devolve se serviu.
    pub(crate) fn keep(&mut self, key: Key, data: Vec<u8>) -> bool {
        if !self.wants(key) || packets(&data).is_none() {
            return false;
        }
        let Some(which) = Which::of(key.kind) else {
            return false;
        };
        self.slot_mut(which).data = Some(data.into());
        true
    }

    /// O som, pra mandar a quem pediu.
    pub(crate) fn data(&self, key: Key) -> Option<Blob> {
        let slot = self.slot(Which::of(key.kind)?);
        slot.data.clone().filter(|_| slot.pick.value == key.mark)
    }

    pub fn view(&self) -> SoundsView {
        let pick = |slot: &Slot| {
            (slot.pick.value != 0).then(|| SoundPick {
                by: slot.pick.stamp.by.clone(),
                data: slot.data.clone(),
            })
        };
        SoundsView {
            enter: pick(&self.enter),
            leave: pick(&self.leave),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_700_000_000_000;

    fn sound(seed: u8) -> Blob {
        pack([[seed; 40].as_slice(), &[seed; 30]]).unwrap()
    }

    #[test]
    fn o_pacote_confere_quantidade_e_tamanho() {
        let blob = sound(1);
        assert_eq!(packets(&blob).unwrap(), [&[1; 40][..], &[1; 30]]);
        assert!(pack([]).is_none());
        assert!(pack([[].as_slice()]).is_none());
        assert!(pack(vec![[1; 20].as_slice(); MAX_PACKETS]).is_some());
        assert!(pack(vec![[1; 20].as_slice(); MAX_PACKETS + 1]).is_none());
        assert!(pack([[1; MAX_PACKET_BYTES + 1].as_slice()]).is_none());
        assert!(pack(vec![[1; 900].as_slice(); 40]).is_none(), "pesado");
        for cut in 0..blob.len() {
            // Só vale cortado no fim de um pacote.
            assert_eq!(packets(&blob[..cut]).is_some(), cut == 43, "{cut}");
        }
    }

    #[test]
    fn vale_a_ultima_troca_e_quem_nao_tem_pede_a_quem_tem() {
        let (mut ana, mut beto) = (GroupSounds::default(), GroupSounds::default());
        assert!(ana.untouched());
        ana.set(Which::Enter, Some(sound(1)), Stamp::new(NOW, "ana"));
        assert!(!ana.untouched());
        assert!(beto.hear([1; 32], &ana.tell(1), NOW));
        assert!(!beto.hear([1; 32], &ana.tell(2), NOW), "nada novo");
        // Sabe quem escolheu, mas ainda toca o padrão.
        let pick = beto.view().enter.unwrap();
        assert_eq!((pick.by.as_str(), pick.data), ("ana", None));
        let need = beto.needs().next().unwrap();
        assert_eq!(need.holders, [[1; 32]]);
        assert!(beto.wants(need.key));
        let data = ana.data(need.key).unwrap();
        assert!(!beto.keep(need.key, b"lixo".to_vec()));
        assert!(beto.keep(need.key, data.to_vec()));
        assert_eq!(beto.needs().count(), 0);
        assert_eq!(beto.view(), ana.view());

        // O Beto volta pro padrão, e a escolha antiga da Ana não desfaz isso.
        let old = ana.tell(3);
        beto.set(Which::Enter, None, Stamp::new(NOW - 50, "beto"));
        assert!(!beto.hear([1; 32], &old, NOW));
        assert!(ana.hear([2; 32], &beto.tell(1), NOW));
        assert_eq!(ana.view(), SoundsView::default());
        assert!(!ana.untouched(), "o padrão também é uma escolha");
    }

    #[test]
    fn carimbo_do_futuro_nao_vale_e_volta_ao_presente() {
        let (mut ana, mut beto) = (GroupSounds::default(), GroupSounds::default());
        let future = NOW + 3_600_000;
        ana.set(Which::Leave, Some(sound(2)), Stamp::new(future, "ana"));
        assert!(!beto.hear([1; 32], &ana.tell(1), NOW));
        assert!(ana.settle(NOW) && !ana.settle(NOW));
        assert!(beto.hear([1; 32], &ana.tell(2), NOW));
    }

    #[test]
    fn o_que_volta_do_disco_estragado_e_pedido_de_novo() {
        let mut ana = GroupSounds::default();
        ana.set(Which::Enter, Some(sound(1)), Stamp::new(NOW, "ana"));
        let text = serde_json::to_string(&ana).unwrap();
        let back: GroupSounds = serde_json::from_str(&text).unwrap();
        assert_eq!(back.clone().clean(), ana);
        let mut broken = back;
        broken.enter.data = Some(sound(9));
        let broken = broken.clean();
        assert_eq!(broken.view().enter.unwrap().data, None);
    }
}
