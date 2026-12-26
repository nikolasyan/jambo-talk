//! O que é grande demais pra ir de uma vez: banner, foto que se mexe e sons do grupo.
//!
//! Tudo passa pela mesma internet que a voz. Por isso só vai pra quem pede, um pedaço
//! pequeno de cada vez e com uma pausa no meio: menos do que uma pessoa falando gasta. O
//! gossip leva cada pedaço a todos, então um envio serve a quem mais precisar.
//!
//! O que identifica um conteúdo é a marca dele ([`mark`]), e não quem o mandou.
//!
//! Lógica pura, sem rede. O [`Outbox`] é de quem manda e o [`Inbox`], de quem pede.

use std::collections::{BTreeMap, VecDeque};

use crate::names;

/// Tamanho de um pedaço.
pub const PART_BYTES: usize = 3 * 1024;

/// De quanto em quanto tempo sai um pedaço. Dá uns 50 kbps, e uma voz gasta 64.
pub const PART_EVERY_MS: u64 = 500;

/// Máximo de pedaços de um conteúdo.
pub const MAX_PARTS: u16 = 40;

/// Sem chegar nada por este tempo, quem mandava parou: pede o próximo.
const QUIET_MS: u64 = 10_000;

/// Quanto esperar pra pedir o mesmo de novo. Aumenta a cada pedido sem resposta.
const AGAIN_MS: u64 = 20_000;

/// Quantas vezes [`AGAIN_MS`], no máximo.
const MAX_WAITS: u64 = 15;

/// Máximo de envios na fila.
const MAX_ORDERS: usize = 16;

/// Máximo de conteúdos chegando ao mesmo tempo.
const MAX_ARRIVING: usize = 4;

/// Máximo de conteúdos estragados lembrados.
const MAX_REFUSED: usize = 32;

/// O que é. O número vai na mensagem e não pode mudar. O 5 é do perfil
/// ([`crate::wire::WANT_PROFILE`]), que não vai em pedaços.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// O banner de um perfil, em data URL.
    Banner = 1,
    /// A foto que se mexe ([`crate::motion`]).
    Motion = 2,
    /// O som de entrada do grupo ([`crate::sounds`]).
    Enter = 3,
    /// O de saída.
    Leave = 4,
}

impl Kind {
    pub fn from_number(number: u8) -> Option<Self> {
        let all = [Self::Banner, Self::Motion, Self::Enter, Self::Leave];
        all.into_iter().find(|kind| *kind as u8 == number)
    }
}

/// Um conteúdo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub kind: Kind,
    pub mark: u32,
}

/// Diz se dois conteúdos são o mesmo sem mandar nenhum. Nunca dá zero, que é não ter nada.
pub fn mark(bytes: &[u8]) -> u32 {
    // FNV-1a.
    let hash = bytes.iter().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    });
    hash.max(1)
}

/// A marca do nome e da foto juntos. O nome entra já limpo, que é como os outros guardam: um que
/// uma versão antiga salvou sem conferir nunca bateria, e seria pedido pra sempre.
pub fn profile_mark(name: &str, avatar: Option<&str>) -> u32 {
    let name = names::fit(name);
    let avatar = avatar.unwrap_or_default().as_bytes();
    mark(&[name.as_bytes(), &[0], avatar].concat())
}

/// Um pedaço que chegou ou que vai sair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub key: Key,
    pub index: u16,
    pub total: u16,
    pub bytes: Vec<u8>,
}

/// Um pedido: os pedaços de `first` até antes de `end`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub key: Key,
    pub to: [u8; 32],
    pub first: u16,
    pub end: u16,
}

/// Algo que falta aqui, e quem pode mandar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub key: Key,
    pub holders: Vec<[u8; 32]>,
}

struct Order {
    key: Key,
    next: u16,
    end: u16,
}

/// O que este PC ainda tem pra mandar.
#[derive(Default)]
pub struct Outbox {
    orders: VecDeque<Order>,
}

impl Outbox {
    /// Põe um pedido na fila. O que já está saindo serve pros dois: quem perdeu o começo
    /// pede ele depois.
    pub fn ask(&mut self, key: Key, first: u16, end: u16) {
        if let Some(order) = self.orders.iter_mut().find(|order| order.key == key) {
            order.end = order.end.max(end);
        } else if self.orders.len() < MAX_ORDERS {
            let next = first;
            self.orders.push_back(Order { key, next, end });
        }
    }

    pub fn clear(&mut self) {
        self.orders.clear();
    }

    /// O próximo pedaço. `content` acha o conteúdo, se ele ainda vale: o que foi trocado no
    /// meio do envio sai da fila.
    pub fn next<C: AsRef<[u8]>>(&mut self, content: impl Fn(Key) -> Option<C>) -> Option<Part> {
        while let Some(order) = self.orders.front_mut() {
            let (key, index) = (order.key, order.next);
            if let Some(content) = content(key) {
                let content = content.as_ref();
                let total = content.len().div_ceil(PART_BYTES).min(MAX_PARTS.into()) as u16;
                if index < total.min(order.end) {
                    order.next += 1;
                    let start = usize::from(index) * PART_BYTES;
                    let end = content.len().min(start + PART_BYTES);
                    return Some(Part {
                        key,
                        index,
                        total,
                        bytes: content[start..end].to_vec(),
                    });
                }
            }
            self.orders.pop_front();
        }
        None
    }
}

/// O que está chegando, e o que já foi pedido.
#[derive(Default)]
pub struct Inbox {
    /// Os pedaços de cada conteúdo, do que começou há mais tempo pro mais novo.
    arriving: Vec<(Key, Vec<Option<Vec<u8>>>)>,
    /// Quando cada um foi pedido, e quantas vezes.
    asked: BTreeMap<Key, (u64, u64)>,
    /// Chegou inteiro e não prestava: não adianta pedir de novo.
    refused: VecDeque<Key>,
    /// Até quando esperar o que já foi pedido.
    busy_until_ms: u64,
}

impl Inbox {
    /// É hora de pedir mais alguma coisa?
    pub fn is_free(&self, now_ms: u64) -> bool {
        now_ms >= self.busy_until_ms
    }

    /// Escolhe o que pedir agora, de tudo o que falta. Uma coisa por vez, pra quem chega num
    /// grupo cheio não receber tudo junto.
    pub fn next(&mut self, needs: &[Need], now_ms: u64) -> Option<Ask> {
        if !self.is_free(now_ms) {
            return None;
        }
        let needed = |key: &Key| needs.iter().any(|need| need.key == *key);
        self.arriving.retain(|(key, _)| needed(key));
        self.asked.retain(|key, _| needed(key));
        let asked = |need: &Need| self.asked.get(&need.key).copied();
        let ready = needs.iter().filter(|need| {
            let waited = asked(need)
                .is_none_or(|(at, times)| now_ms >= at + AGAIN_MS * times.min(MAX_WAITS));
            waited && !need.holders.is_empty() && !self.refused.contains(&need.key)
        });
        let need = ready.min_by_key(|need| asked(need).map(|(at, times)| (times, at)))?;
        let key = need.key;
        let (at, times) = self.asked.entry(key).or_default();
        // Quem não respondeu pode ter saído: tenta outro.
        let to = need.holders[*times as usize % need.holders.len()];
        (*at, *times) = (now_ms, *times + 1);
        self.busy_until_ms = now_ms + QUIET_MS;
        let parts = self.arriving.iter().find(|(k, _)| *k == key);
        let (first, end) = parts.map_or((0, MAX_PARTS), |(_, parts)| gap(parts));
        Some(Ask {
            key,
            to,
            first,
            end,
        })
    }

    /// Recebe um pedaço de algo que falta aqui. Devolve o conteúdo quando completa.
    pub fn hear(&mut self, part: Part, now_ms: u64) -> Option<Vec<u8>> {
        let Part {
            key,
            index,
            total,
            bytes,
        } = part;
        if self.refused.contains(&key) {
            return None;
        }
        // De outro tamanho não é o mesmo conteúdo: começa de novo.
        self.arriving
            .retain(|(k, parts)| *k != key || parts.len() == usize::from(total));
        let at = match self.arriving.iter().position(|(k, _)| *k == key) {
            Some(at) => at,
            None => {
                if self.arriving.len() >= MAX_ARRIVING {
                    self.arriving.remove(0);
                }
                self.arriving.push((key, vec![None; total.into()]));
                self.arriving.len() - 1
            }
        };
        *self.arriving[at].1.get_mut(usize::from(index))? = Some(bytes);
        self.busy_until_ms = now_ms + QUIET_MS;
        if self.arriving[at].1.iter().any(Option::is_none) {
            return None;
        }
        let (_, parts) = self.arriving.remove(at);
        self.busy_until_ms = now_ms;
        let whole = parts.into_iter().flatten().flatten().collect::<Vec<u8>>();
        (mark(&whole) == key.mark).then_some(whole)
    }

    /// O conteúdo chegou inteiro e não prestava.
    pub fn refuse(&mut self, key: Key) {
        if self.refused.len() >= MAX_REFUSED {
            self.refused.pop_front();
        }
        self.refused.push_back(key);
    }
}

/// O primeiro buraco entre os pedaços.
fn gap(parts: &[Option<Vec<u8>>]) -> (u16, u16) {
    let first = parts.iter().position(Option::is_none).unwrap_or(0);
    let len = parts[first..].iter().take_while(|part| part.is_none());
    (first as u16, (first + len.count()) as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(size: usize, seed: u8) -> Vec<u8> {
        (0..size).map(|n| (n / 7) as u8 ^ seed).collect()
    }

    fn key(kind: Kind, bytes: &[u8]) -> Key {
        let mark = mark(bytes);
        Key { kind, mark }
    }

    fn need(key: Key, holders: &[u8]) -> Need {
        let holders = holders.iter().map(|n| [*n; 32]).collect();
        Need { key, holders }
    }

    fn drain(outbox: &mut Outbox, bytes: &[u8]) -> Vec<Part> {
        std::iter::from_fn(|| outbox.next(|_| Some(bytes))).collect()
    }

    #[test]
    fn vai_em_pedacos_e_chega_igual_em_qualquer_ordem() {
        for size in [1, PART_BYTES, PART_BYTES + 1, 96 * 1024] {
            let bytes = content(size, 3);
            let key = key(Kind::Motion, &bytes);
            let mut outbox = Outbox::default();
            outbox.ask(key, 0, MAX_PARTS);
            outbox.ask(key, 0, MAX_PARTS);
            let mut parts = drain(&mut outbox, &bytes);
            assert_eq!(parts.len(), size.div_ceil(PART_BYTES), "um envio só");
            assert!(parts.iter().all(|p| p.bytes.len() <= PART_BYTES));
            parts.reverse();
            let mut inbox = Inbox::default();
            let last = parts.pop().unwrap();
            for part in parts {
                assert_eq!(inbox.hear(part, 0), None);
            }
            assert_eq!(inbox.hear(last, 0), Some(bytes));
        }
    }

    /// O que foi prometido: um envio gasta menos que uma voz.
    #[test]
    fn o_ritmo_e_menor_que_o_de_uma_voz() {
        let bits = (PART_BYTES as u64 + 200) * 8 * 1_000 / PART_EVERY_MS;
        assert!(bits < 64_000, "{bits}");
        assert!(crate::motion::MAX_BYTES <= PART_BYTES * usize::from(MAX_PARTS));
    }

    #[test]
    fn pede_so_o_que_se_perdeu() {
        let bytes = content(5 * PART_BYTES, 1);
        let key = key(Kind::Banner, &bytes);
        let needs = [need(key, &[1])];
        let mut inbox = Inbox::default();
        let ask = inbox.next(&needs, 0).unwrap();
        assert_eq!((ask.first, ask.end), (0, MAX_PARTS));
        let mut outbox = Outbox::default();
        outbox.ask(key, ask.first, ask.end);
        for part in drain(&mut outbox, &bytes) {
            if ![1, 2].contains(&part.index) {
                assert_eq!(inbox.hear(part, 2_000), None);
            }
        }
        assert_eq!(inbox.next(&needs, 11_000), None, "ainda pode estar vindo");
        let ask = inbox.next(&needs, 20_000).unwrap();
        assert_eq!((ask.first, ask.end), (1, 3));
        outbox.ask(key, ask.first, ask.end);
        let parts = drain(&mut outbox, &bytes);
        assert_eq!(parts.len(), 2);
        let done = parts.into_iter().filter_map(|p| inbox.hear(p, 21_000));
        assert_eq!(done.collect::<Vec<_>>(), [bytes]);
        assert!(inbox.is_free(21_000), "já pode pedir o próximo");
    }

    #[test]
    fn pede_uma_coisa_por_vez_e_troca_de_quem_nao_responde() {
        let (one, two) = (content(10, 1), content(10, 2));
        let (one, two) = (key(Kind::Enter, &one), key(Kind::Banner, &two));
        let needs = [need(one, &[1, 2]), need(two, &[3])];
        let mut inbox = Inbox::default();
        let mut asks = Vec::new();
        for now in (0..200_000).step_by(500) {
            let ask = inbox.next(&needs, now);
            asks.extend(ask.map(|ask| (now, ask.key, ask.to[0])));
        }
        assert_eq!(asks[..2], [(0, one, 1), (10_000, two, 3)]);
        assert_eq!(asks[2], (20_000, one, 2), "o outro que tem");
        // Quem nunca responde é cada vez menos procurado.
        assert!(asks.len() <= 8, "{asks:?}");
        // Ninguém tem, ou já não precisa: não pede.
        assert_eq!(inbox.next(&[need(one, &[])], 9_000_000), None);
        assert_eq!(inbox.next(&[], 9_000_000), None);
        assert!(inbox.asked.is_empty());
    }

    #[test]
    fn conteudo_trocado_no_meio_sai_da_fila() {
        let bytes = content(9_000, 1);
        let old = key(Kind::Banner, &bytes);
        let mut outbox = Outbox::default();
        outbox.ask(old, 0, MAX_PARTS);
        assert!(outbox.next(|_| Some(&bytes)).is_some());
        assert!(outbox.next(|_| None::<Vec<u8>>).is_none());
        assert!(outbox.next(|_| Some(&bytes)).is_none());
        for n in 0..100 {
            outbox.ask(Key { mark: n, ..old }, 0, 1);
        }
        assert_eq!(drain(&mut outbox, &bytes).len(), MAX_ORDERS);
    }

    #[test]
    fn pedaco_estranho_nao_quebra_nem_enche_a_memoria() {
        let mut inbox = Inbox::default();
        let part = |mark, index, total| Part {
            key: Key {
                kind: Kind::Leave,
                mark,
            },
            index,
            total,
            bytes: vec![1; 10],
        };
        assert_eq!(inbox.hear(part(1, 0, 0), 0), None);
        assert_eq!(inbox.hear(part(1, 9, 3), 0), None);
        for mark in 0..500 {
            assert_eq!(inbox.hear(part(mark, 0, 3), 0), None);
        }
        assert!(inbox.arriving.len() <= MAX_ARRIVING);
        // Completo, mas não é o que a marca diz.
        assert_eq!(inbox.hear(part(7, 0, 1), 0), None);
        // O que não presta não é mais pedido nem juntado.
        let bytes = content(10, 1);
        let key = key(Kind::Leave, &bytes);
        inbox.refuse(key);
        assert_eq!(inbox.next(&[need(key, &[1])], 100_000), None);
    }
}
