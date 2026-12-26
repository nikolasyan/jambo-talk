//! Sobe o som da tela que sai baixo demais.
//!
//! O Windows entrega o som de cada programa já com o volume que a pessoa pôs nele, mas antes do
//! volume geral. Quem deixa os programas baixos e o fone alto ouve bem, e a galera não ouve nada
//! (25/12/2026: a tela de um amigo chegava uns 25 dB abaixo do normal).
//!
//! Só sobe, nunca baixa, e quem já está num volume bom sai igual. A conta olha a parte **alta**
//! do que tocou há pouco: uma cena quieta não vira barulho, e um susto derruba o ganho na hora.

use crate::{
    level::{power, ramp, to_db, Limiter, Meter},
    pcm::{CHANNELS, CHUNK_FRAMES, RATE},
};

/// Onde a parte alta do som deve ficar, em dB.
const TARGET: f32 = -30.0;
/// O máximo que sobe.
const MOST: f32 = 36.0;
/// Mais baixo que isto é chiado: não conta pra subir.
const FLOOR: f32 = -75.0;
/// Um pedaço nunca passa disto por causa do ganho.
const LOUDEST: f32 = -14.0;

const CHUNKS_PER_SECOND: f32 = RATE as f32 / CHUNK_FRAMES as f32;
/// O ganho sobe no máximo 6 dB por segundo. Pra descer, não espera.
const RISE: f32 = 6.0 / CHUNKS_PER_SECOND;
/// O alto de há pouco é esquecido devagar: 1 dB a cada 4 s.
const FORGET: f32 = 0.25 / CHUNKS_PER_SECOND;

/// Som que existe, mas quase não se ouve nem subindo.
const FAINT: f32 = -60.0;
/// Deixou de ser fraco. Longe do de cima, pra não ficar indo e voltando.
const FINE: f32 = -55.0;
/// Abaixo disto, não há nada tocando.
const NOTHING: f32 = -90.0;
/// Quanto tempo de som fraco até avisar.
const PATIENCE: u32 = 20 * CHUNKS_PER_SECOND as u32;

pub(crate) struct Boost {
    meter: Meter,
    /// A parte alta do que tocou há pouco, em dB.
    loud: Option<f32>,
    /// Quanto está subindo, em dB.
    gain: f32,
    limiter: Limiter,
    /// Pedaços seguidos de som fraco.
    faint_for: u32,
    faint: bool,
}

impl Boost {
    pub fn new() -> Self {
        Self {
            // 0,2 s de som em estéreo.
            meter: Meter::new(0.2 * CHANNELS as f32),
            loud: None,
            gain: 0.0,
            limiter: Limiter::new(CHANNELS, 0.98),
            faint_for: 0,
            faint: false,
        }
    }

    /// Trata um pedaço de 20 ms. Devolve se o som ficou fraco demais, ou deixou de ser, só
    /// quando isso muda.
    pub fn process(&mut self, samples: &mut [f32]) -> Option<bool> {
        crate::level::repair(samples);
        let now = self.meter.push(samples);
        if now > FLOOR {
            let before = self.loud.map_or(now, |loud| loud - FORGET);
            self.loud = Some(now.max(before));
        }
        let wanted = self
            .loud
            .map_or(0.0, |loud| (TARGET - loud).clamp(0.0, MOST));
        let room = (LOUDEST - to_db(power(samples))).max(0.0);
        let next = wanted.min(room).min(self.gain + RISE);
        // Descendo, em 2 ms, e já de perto: com o ganho de antes, o começo de um susto
        // sairia no máximo. Subindo, no pedaço todo.
        let over = if next < self.gain { 96 } else { CHUNK_FRAMES };
        let from = self.gain.min(next + 3.0);
        ramp(samples, CHANNELS, times(from), times(next), over);
        self.gain = next;
        self.limiter.process(samples);
        self.judge(now)
    }

    fn judge(&mut self, now: f32) -> Option<bool> {
        let loud = self.loud.unwrap_or(now);
        if loud > FINE {
            self.faint_for = 0;
            return std::mem::take(&mut self.faint).then_some(false);
        }
        if now > NOTHING && loud < FAINT {
            self.faint_for += 1;
        }
        if self.faint || self.faint_for < PATIENCE {
            return None;
        }
        self.faint = true;
        Some(true)
    }
}

/// De dB pra multiplicar. Zero dB é exatamente 1: o som sai intacto.
fn times(db: f32) -> f32 {
    if db == 0.0 {
        1.0
    } else {
        10f32.powf(db / 20.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Toca um tom com esta média, em dB, e devolve a média que saiu no último segundo, o maior
    /// pico e o que foi avisado.
    fn play(boost: &mut Boost, db: f32, seconds: usize) -> (f32, f32, Vec<bool>) {
        let height = times(db) * 2f32.sqrt();
        let (mut last, mut peak, mut told) = (Vec::new(), 0f32, Vec::new());
        for chunk in 0..seconds * 50 {
            let mut samples: Vec<f32> = (0..CHUNK_FRAMES)
                .flat_map(|i| {
                    let t = (chunk * CHUNK_FRAMES + i) as f32 / RATE as f32;
                    [height * (t * 440.0 * std::f32::consts::TAU).sin(); CHANNELS]
                })
                .collect();
            told.extend(boost.process(&mut samples));
            peak = samples.iter().fold(peak, |p, s| p.max(s.abs()));
            if chunk >= (seconds - 1) * 50 {
                last.push(power(&samples));
            }
        }
        (
            to_db(last.iter().sum::<f32>() / last.len() as f32),
            peak,
            told,
        )
    }

    #[test]
    fn o_som_baixo_chega_num_volume_bom_em_poucos_segundos() {
        let mut boost = Boost::new();
        let (out, peak, told) = play(&mut boost, -58.0, 7);
        assert!((out - TARGET).abs() < 1.0, "{out}");
        assert!(peak < 0.1 && told.is_empty());
    }

    #[test]
    fn quem_ja_esta_num_volume_bom_sai_igual() {
        for db in [-30.0, -20.0, -6.0] {
            let (out, ..) = play(&mut Boost::new(), db, 3);
            assert!((out - db).abs() < 0.2, "{db} virou {out}");
        }
    }

    #[test]
    fn um_susto_depois_do_som_baixo_nao_sai_mais_alto_que_ele_mesmo() {
        let mut boost = Boost::new();
        play(&mut boost, -58.0, 10);
        let (out, peak, _) = play(&mut boost, -10.0, 1);
        assert!(peak <= times(-10.0) * 2f32.sqrt() * 1.6, "{peak}");
        assert!((out + 10.0).abs() < 0.5, "{out}");
        // E a cena quieta logo depois não sobe de uma vez.
        let (out, ..) = play(&mut boost, -58.0, 5);
        assert!(out < -55.0, "{out}");
    }

    #[test]
    fn silencio_e_chiado_nao_sobem_e_silencio_nao_e_som_fraco() {
        let mut boost = Boost::new();
        for _ in 0..50 * 60 {
            let mut samples = vec![0.0; CHUNK_FRAMES * CHANNELS];
            assert_eq!(boost.process(&mut samples), None);
            assert!(samples.iter().all(|s| *s == 0.0));
        }
        let (out, ..) = play(&mut boost, -80.0, 3);
        assert!((out + 80.0).abs() < 0.5, "{out}");
    }

    #[test]
    fn som_quase_mudo_avisa_uma_vez_e_o_aviso_sai_quando_melhora() {
        let mut boost = Boost::new();
        assert!(play(&mut boost, -68.0, 15).2.is_empty());
        assert_eq!(play(&mut boost, -68.0, 30).2, [true]);
        assert_eq!(play(&mut boost, -40.0, 5).2, [false]);
        assert_eq!(
            play(&mut Boost::new(), -80.0, 30).2,
            [true],
            "nem dá pra subir"
        );
    }

    #[test]
    fn um_numero_estragado_nao_deixa_o_som_mudo_pra_sempre() {
        let mut boost = Boost::new();
        let mut bad = vec![f32::NAN; CHUNK_FRAMES * CHANNELS];
        boost.process(&mut bad);
        assert!(bad.iter().all(|s| s.is_finite()));
        let (out, ..) = play(&mut boost, -58.0, 7);
        assert!((out - TARGET).abs() < 1.0, "{out}");
    }
}
