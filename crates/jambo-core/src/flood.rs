//! Quem manda mensagens demais no grupo é ignorado até parar.
//!
//! Cada pessoa tem uma folga que se gasta a cada mensagem e volta com o tempo. Um app normal
//! nem chega perto do limite. O que se perde aqui se acerta sozinho: a presença, os canais e a
//! marca do perfil são anunciados de tempos em tempos.
//!
//! Isto poupa a tela e o disco deste PC. A internet não: quem repassa a mensagem é o gossip,
//! antes de ela chegar aqui.
//!
//! Lógica pura, sem rede.

use std::collections::HashMap;

/// Quantas mensagens de uma vez. Sair clicando em tudo gasta umas dezenas.
const BURST: f64 = 200.0;
/// Quantas voltam por segundo. O app manda umas 5, com um banner a caminho.
const PER_SEC: f64 = 20.0;
/// Quantos bytes de uma vez: vários perfis no tamanho máximo.
const BURST_BYTES: f64 = 1024.0 * 1024.0;
const BYTES_PER_SEC: f64 = 64.0 * 1024.0;

/// Máximo de pessoas acompanhadas. A chave é de graça pra quem quer incomodar.
const MAX_PEOPLE: usize = 256;

#[derive(Debug, Clone, Copy)]
struct Slack {
    messages: f64,
    bytes: f64,
    at_ms: u64,
    ignored: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Fine,
    /// Passou do limite agora. Só na primeira vez, pra o registro não encher também.
    TooMuch,
    /// Continua passando.
    Still,
}

#[derive(Debug, Default)]
pub struct Flood(HashMap<[u8; 32], Slack>);

impl Flood {
    /// Chegou uma mensagem de `who`. Dá pra tratar?
    pub fn hear(&mut self, who: [u8; 32], bytes: usize, now_ms: u64) -> Verdict {
        if self.0.len() >= MAX_PEOPLE && !self.0.contains_key(&who) {
            // Quem está quieto há mais tempo já tem a folga inteira de volta.
            let quiet = self.0.iter().min_by_key(|(_, slack)| slack.at_ms);
            if let Some(quiet) = quiet.map(|(who, _)| *who) {
                self.0.remove(&quiet);
            }
        }
        let slack = self.0.entry(who).or_insert(Slack {
            messages: BURST,
            bytes: BURST_BYTES,
            at_ms: now_ms,
            ignored: false,
        });
        let secs = now_ms.saturating_sub(slack.at_ms) as f64 / 1000.0;
        slack.at_ms = now_ms;
        slack.messages = (slack.messages + secs * PER_SEC).min(BURST);
        slack.bytes = (slack.bytes + secs * BYTES_PER_SEC).min(BURST_BYTES);
        let size = bytes as f64;
        if slack.messages >= 1.0 && slack.bytes >= size {
            slack.messages -= 1.0;
            slack.bytes -= size;
            // Só com metade da folga de volta o incômodo acabou, e um novo vale outro registro.
            slack.ignored &= slack.messages < BURST / 2.0 || slack.bytes < BURST_BYTES / 2.0;
            Verdict::Fine
        } else if std::mem::replace(&mut slack.ignored, true) {
            Verdict::Still
        } else {
            Verdict::TooMuch
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANA: [u8; 32] = [1; 32];
    const BETO: [u8; 32] = [2; 32];

    #[test]
    fn um_app_normal_nunca_e_ignorado() {
        let mut flood = Flood::default();
        // Uma hora com um pedaço de banner e um pedido a cada meio segundo, a presença a cada 5 s
        // e um perfil no tamanho máximo a cada 30 s.
        for half in 0..7_200u64 {
            let now = half * 500;
            let mut sizes = vec![3_300, 200];
            if half % 10 == 0 {
                sizes.extend([200, 200]);
            }
            if half % 60 == 0 {
                sizes.extend([50_000, 20_000, 300]);
            }
            for size in sizes {
                assert_eq!(flood.hear(ANA, size, now), Verdict::Fine, "{now} ms");
            }
        }
        // Clicar em tudo de uma vez também passa.
        for _ in 0..100 {
            assert_eq!(flood.hear(BETO, 300, 0), Verdict::Fine);
        }
    }

    #[test]
    fn quem_exagera_e_ignorado_so_ele_e_so_ate_parar() {
        for (size, now_and_then) in [(100, 5), (50_000, 100)] {
            let mut flood = Flood::default();
            let mut heard = Vec::new();
            // Dez segundos sem parar.
            for n in 0..10_000 / now_and_then {
                heard.push(flood.hear(ANA, size, n * now_and_then));
            }
            let count = |what| heard.iter().filter(|v| **v == what).count();
            assert_eq!(count(Verdict::TooMuch), 1, "um registro só");
            assert!(count(Verdict::Still) > heard.len() / 2);
            assert_eq!(flood.hear(BETO, size, 10_000), Verdict::Fine);
            // Parou: volta a ser ouvida.
            assert_eq!(flood.hear(ANA, size, 11_000), Verdict::Fine);
        }
    }

    #[test]
    fn muitas_chaves_nao_enchem_a_memoria() {
        let mut flood = Flood::default();
        for n in 0..10_000u64 {
            let mut who = [0; 32];
            who[..8].copy_from_slice(&n.to_le_bytes());
            flood.hear(who, 100, n);
        }
        assert_eq!(flood.0.len(), MAX_PEOPLE);
    }
}
