//! Os formatos do som, sempre a 48 kHz. O da tela sai em estéreo de 16 bits; a voz anda
//! aqui dentro em mono, de -1 a 1, 10 ms por vez.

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
    pending: Vec<i16>,
    /// A hora da primeira amostra de `pending`, em microssegundos.
    began: u64,
}

impl Chunker {
    const SIZE: usize = CHUNK_FRAMES * CHANNELS;

    /// Recebe como o Windows mistura por dentro (-1 a 1, com casas decimais). Pedir já
    /// em 16 bits faria ele somar um chiado mínimo, e silêncio deixaria de ser zero.
    ///
    /// `at` é a hora da primeira amostra, em microssegundos. Cada pedaço sai com a dele.
    pub fn push(&mut self, samples: &[f32], at: u64, emit: impl FnMut(&[i16], u64)) {
        self.arrived(at);
        self.pending.extend(samples.iter().map(|s| to_i16(*s)));
        self.flush(emit);
    }

    /// O que já esperava veio logo antes de `at`.
    fn arrived(&mut self, at: u64) {
        self.began = at.saturating_sub(micros(self.pending.len() / CHANNELS));
    }

    fn flush(&mut self, mut emit: impl FnMut(&[i16], u64)) {
        let whole = self.pending.len() / Self::SIZE * Self::SIZE;
        for start in (0..whole).step_by(Self::SIZE) {
            let at = self.began + micros(start / CHANNELS);
            emit(&self.pending[start..start + Self::SIZE], at);
        }
        self.pending.drain(..whole);
    }

    /// O Windows avisou que esse trecho é silêncio, sem preencher as amostras.
    pub fn push_silence(&mut self, frames: usize, at: u64, emit: impl FnMut(&[i16], u64)) {
        self.arrived(at);
        self.pending
            .resize(self.pending.len() + frames * CHANNELS, 0);
        self.flush(emit);
    }
}

/// Vários programas juntos podem passar de 1: aí fica no máximo, sem dar a volta.
fn to_i16(sample: f32) -> i16 {
    (sample * f32::from(i16::MAX)).round() as i16
}

/// As amostras como vão pra tela: 16 bits, o byte menor primeiro.
pub fn to_bytes(samples: &[i16]) -> Vec<u8> {
    samples.iter().flat_map(|s| s.to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junta_em_pedacos_iguais_sem_perder_nem_trocar_a_ordem() {
        let sent: Vec<i16> = (0..5_000).collect();
        let (mut chunker, mut got) = (Chunker::default(), Vec::new());
        let (mut sizes, mut at, mut times) = (Vec::new(), 1_000, Vec::new());
        let loud: Vec<f32> = sent
            .iter()
            .map(|s| f32::from(*s) / f32::from(i16::MAX))
            .collect();
        for part in loud.chunks(882) {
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
        assert!(got[5_000..].iter().all(|s| *s == 0));
        assert_eq!(got.len(), 5760);
    }

    #[test]
    fn som_alto_demais_fica_no_maximo() {
        assert_eq!(
            [0.0, 1.0, 3.0, -3.0, f32::NAN].map(to_i16),
            [0, i16::MAX, i16::MAX, i16::MIN, 0]
        );
    }

    #[test]
    fn a_hora_vira_quadros_sem_estourar() {
        assert_eq!([0, 20_000, 1_000_000].map(frames), [0, 960, 48_000]);
        assert_eq!(micros(960), 20_000);
        assert!(frames(u64::MAX) > 0);
    }

    #[test]
    fn os_bytes_vao_com_o_menor_primeiro() {
        assert_eq!(to_bytes(&[1, -2]), [1, 0, 0xfe, 0xff]);
    }
}
