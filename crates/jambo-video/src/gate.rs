//! A porta de quem recebe: decide, quadro a quadro, o que vai pro descompressor.
//!
//! Faltou um quadro, ou veio um estragado: para no último bom, pede um quadro-chave e só
//! volta nele. Só regra, sem Windows, pra dar pra testar cada caso.

use std::collections::BTreeMap;

use crate::{
    error::Reject,
    h264::{self, Contents},
};

/// Um quadro comprimido, do jeito que vai pela rede.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    /// H.264 em Annex B. Os quadros-chave trazem SPS e PPS.
    pub data: Vec<u8>,
    pub keyframe: bool,
    /// Hora da captura no relógio de quem mandou, em microssegundos.
    pub time_us: u64,
    /// Sobe de um em um em cada trilha. É por ela que se sabe que faltou um.
    pub sequence: u64,
}

/// De quanto em quanto tempo o pedido de quadro-chave se repete, em microssegundos.
pub const ASK_EVERY_US: u64 = 1_000_000;

/// Quadros por segundo que se aceita: os 60 combinados, com folga pro relógio dos dois PCs. É o
/// mesmo número do `jambo-core`. O outro é a folga pro que chega junto depois de um engasgo.
const MAX_FPS: u64 = 75;
const BURST: u64 = 90;

/// Quanto esperar um quadro que se atrasou, antes de dar ele por perdido.
const LATE_US: u64 = 120_000;

/// Quantos quadros adiantados cabem na espera, e quantos bytes.
const MOST_HELD: usize = 8;
const MOST_HELD_BYTES: usize = 4 << 20;

/// Um quadro-chave atrasado mais que isto não se atrasou: quem manda recomeçou a contar.
const RESTARTED: u64 = 60;

/// Tantos quadros velhos seguidos, sem nenhum novo no meio, também querem dizer isso.
const MOST_OLD: u32 = 8;

/// Põe em ordem o que chega: cada quadro vem num stream próprio, e um pequeno pode passar na
/// frente de um grande. Sem isto, cada ultrapassagem pareceria uma perda.
#[derive(Debug, Default)]
pub struct Order {
    next: Option<u64>,
    held: BTreeMap<u64, Packet>,
    /// Desde quando falta o próximo.
    missing_since: Option<u64>,
    /// Quantos quadros velhos chegaram seguidos.
    old: u32,
}

impl Order {
    /// Guarda um quadro até a vez dele. Devolve `true` se a contagem recomeçou sem ninguém
    /// avisar: quem mandava caiu e voltou. O que vier depois é outra trilha.
    #[must_use]
    pub fn push(&mut self, packet: Packet) -> bool {
        let behind = self
            .next
            .map_or(0, |next| next.saturating_sub(packet.sequence));
        if behind == 0 {
            self.old = 0;
            self.held.entry(packet.sequence).or_insert(packet);
            return false;
        }
        self.old += 1;
        let fresh_start = behind > RESTARTED
            && h264::inspect(&packet.data).is_ok_and(|contents| contents.keyframe);
        if !fresh_start && self.old < MOST_OLD {
            return false;
        }
        *self = Self::default();
        self.held.insert(packet.sequence, packet);
        true
    }

    /// O próximo quadro que já pode seguir.
    pub fn pop(&mut self, now: u64) -> Option<Packet> {
        let first = self.held.first_entry()?;
        let in_order = self.next.is_none_or(|next| next == *first.key());
        if !in_order {
            let since = *self.missing_since.get_or_insert(now);
            let keyframe = self.held.values().any(|packet| packet.keyframe);
            let late = now.saturating_sub(since) >= LATE_US;
            // Com um quadro-chave na mão, o que faltava não faz mais falta.
            let bytes: usize = self.held.values().map(|packet| packet.data.len()).sum();
            let full = self.held.len() > MOST_HELD || bytes > MOST_HELD_BYTES;
            if !late && !keyframe && !full {
                return None;
            }
        }
        let (sequence, packet) = self.held.pop_first()?;
        self.next = Some(sequence.saturating_add(1));
        self.missing_since = None;
        Some(packet)
    }

    /// Quanto falta pra desistir de quem se atrasou, em microssegundos.
    pub fn patience(&self, now: u64) -> Option<u64> {
        self.missing_since
            .map(|since| (since + LATE_US).saturating_sub(now))
    }

    /// Joga fora o que está esperando.
    pub fn clear(&mut self) {
        self.held.clear();
        self.missing_since = None;
    }
}

/// O que fazer com um quadro que chegou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Pode descomprimir.
    Decode(Contents),
    /// Joga fora: depende de um quadro que não veio.
    Skip,
    /// Joga fora: passa do limite ou não é vídeo. Quem insiste perde a conexão.
    Reject(Reject),
}

#[derive(Debug, Default)]
pub struct Gate {
    /// O próximo número esperado. `None`: parado, esperando um quadro-chave.
    next: Option<u64>,
    /// O maior número que já passou por aqui: atrasado não volta a imagem no tempo.
    newest: Option<u64>,
    asked_at: Option<u64>,
    /// Quanto da folga já foi gasto, em microssegundos de vídeo.
    spent: u64,
    checked_at: u64,
}

impl Gate {
    pub fn check(&mut self, packet: &Packet, now: u64) -> Verdict {
        let cost = 1_000_000 / MAX_FPS;
        self.spent = self
            .spent
            .saturating_sub(now.saturating_sub(self.checked_at));
        self.checked_at = self.checked_at.max(now);
        if self.spent + cost > BURST * cost {
            self.stop();
            return Verdict::Reject(Reject::TooFast);
        }
        self.spent += cost;

        let contents = match h264::inspect(&packet.data) {
            Ok(contents) => contents,
            Err(why) => {
                self.stop();
                return Verdict::Reject(why);
            }
        };
        // Atrasado ou repetido: a imagem já passou dele.
        if self.newest.is_some_and(|newest| packet.sequence <= newest) {
            return Verdict::Skip;
        }
        // Vale o que está nos bytes, não o que o outro lado diz.
        if !contents.keyframe && self.next != Some(packet.sequence) {
            self.stop();
            return Verdict::Skip;
        }
        self.newest = Some(packet.sequence);
        self.next = packet.sequence.checked_add(1);
        Verdict::Decode(contents)
    }

    /// Para no último quadro bom até vir um quadro-chave.
    pub fn stop(&mut self) {
        self.next = None;
    }

    /// Os números recomeçaram. O limite de pedidos continua valendo.
    pub fn recount(&mut self) {
        self.next = None;
        self.newest = None;
    }

    /// Começa outra trilha, que ainda não teve pedido nenhum.
    pub fn restart(&mut self) {
        self.recount();
        self.asked_at = None;
    }

    pub fn is_waiting(&self) -> bool {
        self.next.is_none()
    }

    /// Daqui a quanto tempo repetir o pedido, se nada mudar.
    pub fn ask_in(&self, now: u64) -> Option<u64> {
        let due = self.asked_at.map_or(0, |at| at + ASK_EVERY_US);
        self.is_waiting().then(|| due.saturating_sub(now))
    }

    /// É hora de pedir um quadro-chave? No máximo um pedido por segundo.
    pub fn should_ask(&mut self, now: u64) -> bool {
        let due = self
            .asked_at
            .is_none_or(|at| now.saturating_sub(at) >= ASK_EVERY_US);
        let ask = self.is_waiting() && due;
        if ask {
            self.asked_at = Some(now);
        }
        ask
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h264::tests::{join, sps};

    const SECOND: u64 = 1_000_000;

    fn packet(sequence: u64, keyframe: bool) -> Packet {
        let sps = sps(120, 68, 4);
        let data = if keyframe {
            join(&[&sps, &[0x68, 0xce, 0x3c, 0x80], &[0x65, 0x88, 0x84]])
        } else {
            join(&[&[0x41, 0x9a, 0x02]])
        };
        Packet {
            data,
            keyframe,
            time_us: sequence * 33_333,
            sequence,
        }
    }

    fn passes(gate: &mut Gate, sequence: u64, keyframe: bool) -> bool {
        let verdict = gate.check(&packet(sequence, keyframe), sequence * 33_333);
        matches!(verdict, Verdict::Decode(_))
    }

    #[test]
    fn quadro_que_passou_na_frente_espera_a_vez() {
        let mut order = Order::default();
        let mut out = Vec::new();
        for sequence in [1, 3, 4, 2, 2, 5] {
            assert!(!order.push(packet(sequence, sequence == 1)));
            out.extend(std::iter::from_fn(|| order.pop(1_000)).map(|p| p.sequence));
        }
        assert_eq!(out, [1, 2, 3, 4, 5]);
    }

    #[test]
    fn quem_se_perdeu_nao_segura_os_outros_pra_sempre() {
        let mut order = Order::default();
        assert!(!order.push(packet(1, true)));
        assert!(order.pop(0).is_some());
        assert!(!order.push(packet(3, false)));
        assert!(order.pop(0).is_none());
        assert_eq!(order.patience(20_000), Some(100_000));
        assert!(order.pop(119_999).is_none());
        assert_eq!(order.pop(120_000).map(|p| p.sequence), Some(3));
        // O perdido, se chegar agora, não volta a imagem no tempo.
        assert!(!order.push(packet(2, false)));
        assert!(order.pop(120_000).is_none());
        // Um quadro-chave libera na hora.
        assert!(!order.push(packet(5, true)));
        assert_eq!(order.pop(120_001).map(|p| p.sequence), Some(5));
        // E uma fila cheia também.
        assert!((7..=15).all(|i| !order.push(packet(i, false))));
        assert!(order.pop(120_002).is_some());
    }

    #[test]
    fn quem_entra_no_meio_espera_o_quadro_chave() {
        let mut gate = Gate::default();
        assert!(!passes(&mut gate, 100, false));
        assert!(gate.should_ask(0));
        assert!(!passes(&mut gate, 101, false));
        assert!(passes(&mut gate, 102, true));
        assert!(passes(&mut gate, 103, false));
        assert!(!gate.should_ask(9 * SECOND));
    }

    #[test]
    fn numeros_que_recomecam_nao_congelam_a_imagem() {
        // Até onde a primeira contagem foi, e se a segunda começa por um quadro-chave.
        for (last, keyframe, patience) in [(500, true, 1), (500, false, 8), (40, true, 8)] {
            let mut order = Order::default();
            assert!(!order.push(packet(last, true)));
            assert!(order.pop(0).is_some());
            let noticed = (1..20).find(|i| order.push(packet(*i, keyframe && *i == 1)));
            assert_eq!(noticed, Some(patience));
            // Daí pra frente, segue a contagem nova.
            assert_eq!(order.pop(0).map(|p| p.sequence), Some(patience));
            assert!(!order.push(packet(patience + 1, false)));
            assert_eq!(order.pop(0).map(|p| p.sequence), Some(patience + 1));
        }
        // Um quadro-chave só um pouco atrasado não volta a imagem no tempo.
        let mut order = Order::default();
        assert!(!order.push(packet(40, true)));
        assert!(order.pop(0).is_some());
        assert!(!order.push(packet(30, true)));
        assert!(order.pop(0).is_none());
    }

    #[test]
    fn quadros_grandes_nao_enchem_a_espera() {
        let mut order = Order::default();
        assert!(!order.push(packet(1, true)));
        assert!(order.pop(0).is_some());
        let big = |sequence| Packet {
            data: vec![0; 2 << 20],
            ..packet(sequence, false)
        };
        for sequence in [3, 4] {
            assert!(!order.push(big(sequence)));
            assert!(order.pop(0).is_none());
        }
        assert!(!order.push(big(5)));
        assert!(order.pop(0).is_some());
    }

    #[test]
    fn quadro_chave_que_nao_abre_nao_vira_enxurrada_de_pedidos() {
        let mut gate = Gate::default();
        let mut asked = 0;
        // Três segundos em que todo quadro-chave passa na porta e falha no descompressor.
        for i in 0..150 {
            let now = SECOND + i * SECOND / 50;
            asked += u32::from(gate.should_ask(now));
            let verdict = gate.check(&packet(i + 1, true), now);
            assert!(matches!(verdict, Verdict::Decode(_)));
            gate.stop();
        }
        assert_eq!(asked, 3);
    }

    #[test]
    fn faltou_um_so_volta_no_quadro_chave() {
        let mut gate = Gate::default();
        assert!(passes(&mut gate, 1, true));
        assert!(passes(&mut gate, 2, false));
        assert!(!passes(&mut gate, 4, false));
        // O que faltava chegou tarde: não conserta mais.
        assert!(!passes(&mut gate, 3, false));
        assert!(!passes(&mut gate, 5, false));
        assert!(passes(&mut gate, 6, true));
        assert!(!passes(&mut gate, 5, true));
        assert!(passes(&mut gate, 7, false));
    }

    #[test]
    fn pede_no_maximo_uma_vez_por_segundo() {
        let mut gate = Gate::default();
        let asked = (0..50).filter(|i| gate.should_ask(i * SECOND / 10)).count();
        assert_eq!(asked, 5);
    }

    #[test]
    fn a_marca_mentirosa_nao_engana() {
        let mut gate = Gate::default();
        let liar = Packet {
            keyframe: true,
            ..packet(1, false)
        };
        assert_eq!(gate.check(&liar, 0), Verdict::Skip);
    }

    #[test]
    fn lixo_para_a_imagem_ate_o_proximo_quadro_chave() {
        let mut gate = Gate::default();
        assert!(passes(&mut gate, 1, true));
        let junk = Packet {
            data: vec![1, 2, 3],
            ..packet(2, false)
        };
        assert_eq!(gate.check(&junk, 0), Verdict::Reject(Reject::Malformed));
        assert!(!passes(&mut gate, 3, false));
        assert!(passes(&mut gate, 4, true));
    }

    #[test]
    fn segura_quem_manda_quadros_demais_mas_nao_uma_rajada() {
        let mut gate = Gate::default();
        // Um segundo de vídeo que chegou todo junto passa.
        let burst =
            (1..=60).all(|i| matches!(gate.check(&packet(i, i == 1), 0), Verdict::Decode(_)));
        assert!(burst);
        let flood = (61..=200)
            .filter(|i| gate.check(&packet(*i, false), 1_000) == Verdict::Reject(Reject::TooFast));
        assert!(flood.count() > 100);
        // A 60 por segundo, e até um pouco mais, passa pra sempre.
        let mut gate = Gate::default();
        assert!((1..20_000).all(|i| {
            matches!(
                gate.check(&packet(i, i == 1), i * SECOND / 62),
                Verdict::Decode(_)
            )
        }));
    }
}
