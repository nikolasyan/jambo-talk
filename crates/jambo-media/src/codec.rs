//! A compressão da voz e do som da tela, atrás de traits. O Opus entra por aqui.

use crate::pcm::{micros, PACKET};

/// O maior pacote de som aceito, em bytes (`docs/rust-total.md`).
pub const MAX_PACKET: usize = 1_000;

/// Que tipo de som é.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Mono.
    Voice,
    /// O som de uma tela compartilhada, em estéreo.
    Screen,
}

impl Kind {
    pub const fn channels(self) -> usize {
        match self {
            Kind::Voice => 1,
            Kind::Screen => 2,
        }
    }
}

/// 20 ms de som comprimido, como vai pela rede.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packet<'a> {
    /// Sobe de um em um a cada pacote **mandado**.
    pub seq: u32,
    /// Quando o som foi captado, em microssegundos no contador do Windows (QPC) de quem
    /// fala. Anda também no mudo: assim quem ouve separa uma pausa de uma perda.
    pub time: u64,
    /// Depois deste vem uma pausa: não há o que disfarçar.
    pub last: bool,
    pub data: &'a [u8],
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a compressão do som falhou: {0}")]
pub struct CodecError(pub String);

/// O pacote chegou estragado. Sem texto: acontece na thread do som, que não aloca.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("um pacote de som chegou estragado")]
pub struct Damaged;

pub trait Encoder: Send {
    /// Comprime 20 ms (canais intercalados) em `out` e devolve quantos bytes usou.
    fn encode(&mut self, pcm: &[f32], out: &mut [u8]) -> Result<usize, CodecError>;
}

/// Roda na thread do som: não pode travar nem escrever no log. O Opus pede memória umas 50
/// vezes por pacote, sempre pouca. É aceito: são microssegundos a cada 20 ms.
pub trait Decoder: Send {
    /// Descomprime 20 ms, enchendo `out`.
    fn decode(&mut self, data: &[u8], out: &mut [f32]) -> Result<(), Damaged>;
    /// Inventa os 20 ms de um pacote que não veio. `next` é o seguinte, se já chegou: o
    /// Opus pode trazer nele uma cópia do que se perdeu.
    fn conceal(&mut self, next: Option<&[u8]>, out: &mut [f32]) -> Result<(), Damaged>;
    /// Esquece tudo: o que vem agora não continua o de antes.
    fn reset(&mut self);
}

pub trait Codec: Send + Sync {
    fn encoder(&self, kind: Kind) -> Result<Box<dyn Encoder>, CodecError>;
    fn decoder(&self, kind: Kind) -> Result<Box<dyn Decoder>, CodecError>;
}

/// O que há num pedaço do microfone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Air {
    /// Tem algo pra mandar neste pedaço.
    pub heard: bool,
    /// E continua no próximo.
    pub goes_on: bool,
}

impl Air {
    pub const ON: Self = Self {
        heard: true,
        goes_on: true,
    };
    pub const OFF: Self = Self {
        heard: false,
        goes_on: false,
    };
}

/// Quanto dura um pacote, em microssegundos.
const PACKET_US: i64 = 20_000;

/// A hora da captura treme: até isto (10 ms), a diferença é corrigida aos poucos. Mais que
/// isto, houve um buraco no som, e a hora pula.
const SHAKE_US: i64 = PACKET_US / 2;

/// Junta o som em pedaços de 20 ms, comprime e numera.
pub struct Packer {
    encoder: Box<dyn Encoder>,
    channels: usize,
    pcm: Box<[f32]>,
    filled: usize,
    /// A hora da primeira amostra de `pcm`.
    began: u64,
    heard: bool,
    seq: u32,
    /// A hora do pacote anterior.
    time: Option<u64>,
    out: Box<[u8]>,
}

impl Packer {
    pub fn new(encoder: Box<dyn Encoder>, kind: Kind) -> Self {
        Self {
            encoder,
            channels: kind.channels(),
            pcm: vec![0.0; PACKET * kind.channels()].into(),
            filled: 0,
            began: 0,
            heard: false,
            seq: 0,
            time: None,
            out: vec![0; MAX_PACKET].into(),
        }
    }

    /// Esquece o pacote pela metade: o som de agora vem de outro lugar.
    pub fn restart(&mut self) {
        self.filled = 0;
        self.heard = false;
    }

    /// Recebe som de qualquer tamanho, captado em `at`, e manda cada pacote que
    /// completar. Com erro, o pacote se perde e quem ouve disfarça: dá pra seguir.
    pub fn push(
        &mut self,
        samples: &[f32],
        at: u64,
        air: Air,
        mut send: impl FnMut(Packet),
    ) -> Result<(), CodecError> {
        let (mut result, mut done) = (Ok(()), 0);
        while done < samples.len() {
            if self.filled == 0 {
                self.began = at + micros(done / self.channels);
            }
            let count = (samples.len() - done).min(self.pcm.len() - self.filled);
            self.pcm[self.filled..self.filled + count]
                .copy_from_slice(&samples[done..done + count]);
            self.filled += count;
            done += count;
            self.heard |= air.heard;
            if self.filled < self.pcm.len() {
                break;
            }
            let time = self.next_time();
            if self.heard {
                match self.encoder.encode(&self.pcm, &mut self.out) {
                    Ok(size) => send(Packet {
                        seq: self.seq,
                        time,
                        last: !air.goes_on,
                        data: &self.out[..size.min(MAX_PACKET)],
                    }),
                    Err(err) => result = Err(err),
                }
                self.seq = self.seq.wrapping_add(1);
            }
            self.filled = 0;
            self.heard = false;
        }
        result
    }

    /// A hora do pacote que completou: nunca volta, e só pula se faltou som.
    fn next_time(&mut self) -> u64 {
        let time = match self.time {
            None => self.began,
            Some(before) => {
                let due = before as i64 + PACKET_US;
                let off = self.began as i64 - due;
                if off > SHAKE_US {
                    self.began
                } else {
                    (due + off.max(-SHAKE_US) / 16) as u64
                }
            }
        };
        self.time = Some(time);
        time
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeCodec;

    #[test]
    fn numera_so_o_que_manda_e_a_hora_anda_no_mudo() {
        let encoder = FakeCodec.encoder(Kind::Voice).unwrap();
        let mut packer = Packer::new(encoder, Kind::Voice);
        let mut sent = Vec::new();
        for block in 0..40 {
            // Fala nos blocos 0 a 9 e 30 a 39; no 10, o volume desce até zero.
            let air = match block {
                0..=9 | 30..=39 => Air::ON,
                10 => Air {
                    heard: true,
                    goes_on: false,
                },
                _ => Air::OFF,
            };
            // A hora do Windows treme um pouco.
            let at = 1_000_000 + block * 10_000 + (block * 37) % 90;
            packer
                .push(&[0.1; 480], at, air, |p| sent.push((p.seq, p.time, p.last)))
                .unwrap();
        }
        assert_eq!(sent.len(), 11);
        assert!(sent.iter().enumerate().all(|(i, p)| p.0 == i as u32));
        assert_eq!(sent.iter().position(|p| p.2), Some(5));
        assert_eq!(sent.iter().filter(|p| p.2).count(), 1);
        let steps: Vec<u64> = sent.windows(2).map(|p| p[1].1 - p[0].1).collect();
        for (i, step) in steps.iter().enumerate() {
            let expected = if i == 5 { 200_000 } else { 20_000 };
            assert!(step.abs_diff(expected) < 50, "{steps:?}");
        }
    }

    #[test]
    fn buraco_no_microfone_vira_pulo_na_hora_e_ela_nunca_volta() {
        let encoder = FakeCodec.encoder(Kind::Voice).unwrap();
        let mut packer = Packer::new(encoder, Kind::Voice);
        let mut times = Vec::new();
        for at in [100_000, 120_000, 500_000, 480_000, 540_000] {
            packer
                .push(&[0.0; 960], at, Air::ON, |p| times.push(p.time))
                .unwrap();
        }
        assert_eq!(times[..3], [100_000, 120_000, 500_000]);
        assert!(times.windows(2).all(|t| t[1] > t[0] + 19_000), "{times:?}");
    }
}
