//! Passa som de uma thread pra outra sem travar nem alocar: um lado só escreve e o
//! outro só lê. A hora da captura vai junto.

use std::sync::{
    atomic::{AtomicI64, AtomicU32, AtomicUsize, Ordering},
    Arc,
};

use crate::pcm::micros;

struct Shared {
    /// Os bits de cada `f32`. O tamanho é potência de 2.
    slots: Box<[AtomicU32]>,
    /// Quantas amostras já foram lidas e escritas. Só crescem.
    read: AtomicUsize,
    written: AtomicUsize,
    /// Quantas não couberam.
    lost: AtomicUsize,
    /// A hora que a amostra número zero teria, pela última escrita.
    origin: AtomicI64,
}

impl Shared {
    fn at(&self, position: usize) -> &AtomicU32 {
        &self.slots[position & (self.slots.len() - 1)]
    }
}

pub struct Writer(Arc<Shared>);
pub struct Reader(Arc<Shared>);

/// Uma fila de um canal só, com lugar pra pelo menos `capacity` amostras.
pub fn ring(capacity: usize) -> (Writer, Reader) {
    let size = capacity.max(1).next_power_of_two();
    let shared = Arc::new(Shared {
        slots: (0..size).map(|_| AtomicU32::new(0)).collect(),
        read: AtomicUsize::new(0),
        written: AtomicUsize::new(0),
        lost: AtomicUsize::new(0),
        origin: AtomicI64::new(0),
    });
    (Writer(shared.clone()), Reader(shared))
}

impl Writer {
    /// Guarda o que couber e joga fora o resto. `at` é a hora da primeira amostra, em
    /// microssegundos.
    pub fn push(&mut self, samples: &[f32], at: u64) {
        let ring = &*self.0;
        let written = ring.written.load(Ordering::Relaxed);
        let used = written.wrapping_sub(ring.read.load(Ordering::Acquire));
        let fits = samples.len().min(ring.slots.len() - used);
        ring.lost.fetch_add(samples.len() - fits, Ordering::Relaxed);
        for (i, sample) in samples[..fits].iter().enumerate() {
            ring.at(written.wrapping_add(i))
                .store(sample.to_bits(), Ordering::Relaxed);
        }
        ring.origin.store(
            (at as i64).wrapping_sub(micros(written) as i64),
            Ordering::Relaxed,
        );
        ring.written
            .store(written.wrapping_add(fits), Ordering::Release);
    }
}

impl Reader {
    /// Quantas amostras esperam.
    pub fn len(&self) -> usize {
        self.0
            .written
            .load(Ordering::Acquire)
            .wrapping_sub(self.0.read.load(Ordering::Relaxed))
    }

    /// Quantas amostras se perderam por falta de lugar desde a última pergunta.
    pub fn take_lost(&self) -> usize {
        self.0.lost.swap(0, Ordering::Relaxed)
    }

    /// A hora da próxima amostra.
    pub fn next_at(&self) -> u64 {
        let read = self.0.read.load(Ordering::Relaxed);
        let origin = self.0.origin.load(Ordering::Relaxed);
        origin.wrapping_add(micros(read) as i64).max(0) as u64
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Enche `out` inteiro e devolve a hora da primeira amostra. Sem o bastante, não
    /// tira nada.
    pub fn pop(&mut self, out: &mut [f32]) -> Option<u64> {
        if self.len() < out.len() {
            return None;
        }
        let at = self.next_at();
        let read = self.0.read.load(Ordering::Relaxed);
        for (i, sample) in out.iter_mut().enumerate() {
            let bits = self.0.at(read.wrapping_add(i)).load(Ordering::Relaxed);
            *sample = f32::from_bits(bits);
        }
        self.skip(out.len());
        Some(at)
    }

    /// Joga fora tudo que espera.
    pub fn clear(&mut self) {
        self.skip(self.len());
    }

    fn skip(&mut self, count: usize) {
        let read = self.0.read.load(Ordering::Relaxed);
        self.0
            .read
            .store(read.wrapping_add(count), Ordering::Release);
    }
}

/// Um número com casas decimais que uma thread muda e outra lê.
pub(crate) struct AtomicF32(AtomicU32);

impl AtomicF32 {
    pub fn new(value: f32) -> Self {
        Self(AtomicU32::new(value.to_bits()))
    }

    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    pub fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entre_threads_chega_tudo_na_ordem() {
        const TOTAL: usize = 200_000;
        const PART: usize = 77;
        let (mut writer, mut reader) = ring(1_000);
        let shared = writer.0.clone();
        let writing = std::thread::spawn(move || {
            for start in (0..TOTAL).step_by(PART) {
                let part: Vec<f32> = (start..start + PART).map(|n| n as f32).collect();
                while start + PART - shared.read.load(Ordering::Acquire) > shared.slots.len() {
                    std::thread::yield_now();
                }
                writer.push(&part, 0);
            }
        });
        let (mut expected, mut out) = (0, [0.0; 50]);
        while expected < TOTAL {
            if reader.pop(&mut out).is_none() {
                std::thread::yield_now();
                continue;
            }
            for sample in out {
                assert_eq!(sample, expected as f32);
                expected += 1;
            }
        }
        writing.join().unwrap();
    }

    #[test]
    fn cheia_joga_fora_o_novo_e_a_hora_acompanha() {
        let (mut writer, mut reader) = ring(960);
        writer.push(&[1.0; 960], 5_000);
        writer.push(&[2.0; 960], 25_000);
        assert_eq!(reader.len(), 1_024);
        let mut out = [0.0; 960];
        assert_eq!(reader.pop(&mut out), Some(5_000));
        assert_eq!(out, [1.0; 960]);
        assert_eq!(reader.pop(&mut out), None);
        // As 896 que não couberam aparecem como um pulo na hora.
        writer.push(&[3.0; 960], 45_000);
        assert_eq!(reader.pop(&mut out[..64]), Some(43_667));
        assert_eq!(reader.pop(&mut out), Some(45_000));
    }
}
