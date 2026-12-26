//! Os formatos do som, sempre a 48 kHz e de -1 a 1. O da tela sai em estéreo, 20 ms por vez;
//! a voz anda aqui dentro em mono, 10 ms por vez.

pub const RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;

/// Quadros (uma amostra de cada lado) em cada pedaço: 20 ms.
pub const CHUNK_FRAMES: usize = RATE as usize / 50;

/// Quadros de voz tratados por vez: 10 ms.
pub const BLOCK: usize = RATE as usize / 100;

/// Quadros em cada pacote da rede: 20 ms.
pub const PACKET: usize = CHUNK_FRAMES;

/// 10 ms de voz, mono.
pub type Block = [f32; BLOCK];

/// Quanto duram `frames`, em microssegundos.
pub(crate) const fn micros(frames: usize) -> u64 {
    frames as u64 * 125 / 6
}

/// Quantos quadros cabem em `micros`.
pub(crate) const fn frames(micros: u64) -> i64 {
    // Nesta ordem não estoura, nem com uma hora absurda vinda da rede.
    (micros / 125 * 6 + micros % 125 * 6 / 125) as i64
}

/// Junta o que o Windows entrega, em tamanhos variados, em pedaços iguais.
#[derive(Default)]
pub struct Chunker {
    pending: Vec<f32>,
    /// A hora da primeira amostra de `pending`, em microssegundos.
    began: u64,
}

impl Chunker {
    const SIZE: usize = CHUNK_FRAMES * CHANNELS;

    /// Recebe como o Windows mistura por dentro (-1 a 1, com casas decimais). Em 16 bits ele
    /// somaria um chiado mínimo, que apareceria quando o [`crate::boost`] sobe um som baixo.
    ///
    /// `at` é a hora da primeira amostra, em microssegundos. Cada pedaço sai com a dele.
    pub fn push(&mut self, samples: &[f32], at: u64, emit: impl FnMut(&[f32], u64)) {
        self.arrived(at);
        self.pending.extend_from_slice(samples);
        self.flush(emit);
    }

    /// O que já esperava veio logo antes de `at`.
    fn arrived(&mut self, at: u64) {
        self.began = at.saturating_sub(micros(self.pending.len() / CHANNELS));
    }

    fn flush(&mut self, mut emit: impl FnMut(&[f32], u64)) {
        let whole = self.pending.len() / Self::SIZE * Self::SIZE;
        for start in (0..whole).step_by(Self::SIZE) {
            let at = self.began + micros(start / CHANNELS);
            emit(&self.pending[start..start + Self::SIZE], at);
        }
        self.pending.drain(..whole);
    }

    /// O Windows avisou que esse trecho é silêncio, sem preencher as amostras.
    pub fn push_silence(&mut self, frames: usize, at: u64, emit: impl FnMut(&[f32], u64)) {
        self.arrived(at);
        self.pending
            .resize(self.pending.len() + frames * CHANNELS, 0.0);
        self.flush(emit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junta_em_pedacos_iguais_sem_perder_nem_trocar_a_ordem() {
        let sent: Vec<f32> = (0..5_000).map(|i| i as f32 / 5_000.0).collect();
        let (mut chunker, mut got) = (Chunker::default(), Vec::new());
        let (mut sizes, mut at, mut times) = (Vec::new(), 1_000, Vec::new());
        for part in sent.chunks(882) {
            chunker.push(part, at, |chunk, at| {
                sizes.push(chunk.len());
                times.push(at);
                got.extend_from_slice(chunk);
            });
            at += micros(part.len() / CHANNELS);
        }
        assert_eq!(sizes, [1920, 1920]);
        // A conta é em microssegundos inteiros: sobra um de diferença.
        assert!(times[0].abs_diff(1_000) <= 2 && times[1].abs_diff(21_000) <= 4);
        assert_eq!(got, sent[..3840]);
        // O resto espera completar.
        chunker.push_silence(CHUNK_FRAMES, at, |chunk, _| got.extend_from_slice(chunk));
        assert_eq!(got[..5_000], sent);
        assert!(got[5_000..].iter().all(|s| *s == 0.0));
        assert_eq!(got.len(), 5760);
    }

    #[test]
    fn a_hora_vira_quadros_sem_estourar() {
        assert_eq!([0, 20_000, 1_000_000].map(frames), [0, 960, 48_000]);
        assert_eq!(micros(960), 20_000);
        assert!(frames(u64::MAX) > 0);
    }
}
