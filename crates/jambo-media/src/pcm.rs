//! O formato do som que sai daqui: 48 kHz, estéreo, 16 bits.

pub const RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;

/// Quadros (uma amostra de cada lado) em cada pedaço: 20 ms.
pub const CHUNK_FRAMES: usize = RATE as usize / 50;

/// Junta o que o Windows entrega, em tamanhos variados, em pedaços iguais.
#[derive(Default)]
pub struct Chunker {
    pending: Vec<i16>,
}

impl Chunker {
    const SIZE: usize = CHUNK_FRAMES * CHANNELS;

    /// Recebe como o Windows mistura por dentro (-1 a 1, com casas decimais). Pedir já
    /// em 16 bits faria ele somar um chiado mínimo, e silêncio deixaria de ser zero.
    pub fn push(&mut self, samples: &[f32], emit: impl FnMut(&[i16])) {
        self.pending.extend(samples.iter().map(|s| to_i16(*s)));
        self.flush(emit);
    }

    fn flush(&mut self, mut emit: impl FnMut(&[i16])) {
        let whole = self.pending.len() / Self::SIZE * Self::SIZE;
        for start in (0..whole).step_by(Self::SIZE) {
            emit(&self.pending[start..start + Self::SIZE]);
        }
        self.pending.drain(..whole);
    }

    /// O Windows avisou que esse trecho é silêncio, sem preencher as amostras.
    pub fn push_silence(&mut self, frames: usize, emit: impl FnMut(&[i16])) {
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
        let (mut chunker, mut got, mut sizes) = (Chunker::default(), Vec::new(), Vec::new());
        let loud: Vec<f32> = sent
            .iter()
            .map(|s| f32::from(*s) / f32::from(i16::MAX))
            .collect();
        for part in loud.chunks(882) {
            chunker.push(part, |chunk| {
                sizes.push(chunk.len());
                got.extend_from_slice(chunk);
            });
        }
        assert_eq!(sizes, [1920, 1920]);
        assert_eq!(got, sent[..3840]);
        // O resto espera completar.
        chunker.push_silence(CHUNK_FRAMES, |chunk| got.extend_from_slice(chunk));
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
    fn os_bytes_vao_com_o_menor_primeiro() {
        assert_eq!(to_bytes(&[1, -2]), [1, 0, 0xfe, 0xff]);
    }
}
