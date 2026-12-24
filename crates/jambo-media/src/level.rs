//! Medir e segurar a altura do som.

use crate::pcm::RATE;

/// O silêncio, em dB. O máximo é 0.
pub const SILENCE_DB: f32 = -100.0;

/// A altura média do som, em dB.
pub struct Meter {
    power: f32,
    /// Quantas amostras a média abrange.
    window: f32,
}

impl Meter {
    /// `seconds`: quanto tempo a média abrange.
    pub fn new(seconds: f32) -> Self {
        Self {
            power: 0.0,
            window: (seconds * RATE as f32).max(1.0),
        }
    }

    /// Conta um pedaço e devolve a altura agora.
    pub fn push(&mut self, samples: &[f32]) -> f32 {
        let weight = (samples.len() as f32 / self.window).min(1.0);
        self.power += (power(samples) - self.power) * weight;
        to_db(self.power)
    }
}

/// A média dos quadrados.
pub(crate) fn power(samples: &[f32]) -> f32 {
    samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32
}

pub(crate) fn to_db(power: f32) -> f32 {
    (10.0 * power.max(1e-10).log10()).max(SILENCE_DB)
}

/// O maior número que o som pode ter no meio das contas. O máximo de verdade é 1.
const SANE: f32 = 16.0;

/// Um número estragado viraria estalo e não sairia mais das contas.
pub(crate) fn repair(samples: &mut [f32]) {
    for sample in samples {
        *sample = if sample.is_finite() {
            sample.clamp(-SANE, SANE)
        } else {
            0.0
        };
    }
}

/// Vai de um volume a outro nos primeiros `over` quadros, pra não estalar.
pub(crate) fn ramp(samples: &mut [f32], channels: usize, from: f32, to: f32, over: usize) {
    if from == 1.0 && to == 1.0 {
        return;
    }
    for (i, frame) in samples.chunks_exact_mut(channels).enumerate() {
        let gain = if i < over {
            from + (to - from) * (i + 1) as f32 / over as f32
        } else {
            to
        };
        frame.iter_mut().for_each(|s| *s *= gain);
    }
}

/// Quadros que o limitador olha pra frente: 1 ms. É também o atraso dele.
pub const LOOK_AHEAD: usize = RATE as usize / 1_000;

/// Quanto o volume volta a cada milissegundo depois de um pico: leva uns 0,3 s.
const RECOVERY: f32 = 0.01;

/// Abaixa o volume só na hora do pico, e nada passa do teto. Sem pico, o som sai
/// intacto, 1 ms depois.
pub struct Limiter {
    channels: usize,
    ceiling: f32,
    /// O milissegundo que ainda não saiu, com até dois canais.
    held: [f32; LOOK_AHEAD * 2],
    /// Até quanto o que está em `held` pode tocar.
    held_gain: f32,
    gain: f32,
}

impl Limiter {
    /// Aceita 1 ou 2 canais.
    pub fn new(channels: usize, ceiling: f32) -> Self {
        Self {
            channels: channels.clamp(1, 2),
            ceiling,
            held: [0.0; LOOK_AHEAD * 2],
            held_gain: 1.0,
            gain: 1.0,
        }
    }

    /// `samples` tem um número inteiro de milissegundos; o que sobrar sai calado.
    pub fn process(&mut self, samples: &mut [f32]) {
        let size = LOOK_AHEAD * self.channels;
        repair(samples);
        let mut parts = samples.chunks_exact_mut(size);
        for part in &mut parts {
            let peak = part.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
            let next_gain = if peak > self.ceiling {
                self.ceiling / peak
            } else {
                1.0
            };
            // O volume no fim deste trecho serve pra ele e pro seguinte.
            let recovered = if self.gain > 0.999 {
                1.0
            } else {
                self.gain + (1.0 - self.gain) * RECOVERY
            };
            let gain = recovered.min(self.held_gain).min(next_gain);
            let held = &mut self.held[..size];
            ramp(held, self.channels, self.gain, gain, LOOK_AHEAD);
            held.iter_mut()
                .for_each(|s| *s = s.clamp(-self.ceiling, self.ceiling));
            held.swap_with_slice(part);
            self.held_gain = next_gain;
            self.gain = gain;
        }
        parts.into_remainder().fill(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(level: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| level * (i as f32 * 0.0576).sin())
            .collect()
    }

    #[test]
    fn o_medidor_mostra_a_altura_do_som() {
        let mut meter = Meter::new(0.02);
        assert_eq!(meter.push(&[0.0; 480]), SILENCE_DB);
        let mut level = 0.0;
        for part in tone(1.0, 48_000).chunks(480) {
            level = meter.push(part);
        }
        assert!((level + 3.0).abs() < 0.3, "{level}");
    }

    #[test]
    fn sem_pico_o_som_sai_igual_1_ms_depois() {
        let sound = tone(0.9, 4_800);
        let mut out = sound.clone();
        Limiter::new(1, 0.98).process(&mut out);
        assert_eq!(out[LOOK_AHEAD..], sound[..sound.len() - LOOK_AHEAD]);
    }

    #[test]
    fn nada_passa_do_teto_nem_num_grito_a_400_por_cento() {
        for channels in [1, 2] {
            let mut limiter = Limiter::new(channels, 0.98);
            let mut out = tone(0.2, 4_800);
            out.extend(tone(4.0, 9_600));
            out[6_000] = 30.0;
            out[6_001] = f32::NAN;
            out[6_002] = f32::INFINITY;
            let calm = tone(0.2, 192_000);
            out.extend(&calm);
            for block in out.chunks_mut(480) {
                limiter.process(block);
            }
            assert!(out.iter().all(|s| s.abs() <= 0.98));
            // Bem depois do grito, o volume já voltou inteiro.
            let delay = LOOK_AHEAD * channels;
            let end = calm.len() - delay;
            assert_eq!(out[out.len() - 960..], calm[end - 960..end]);
        }
    }
}
