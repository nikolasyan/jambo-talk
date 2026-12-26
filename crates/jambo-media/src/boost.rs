//! Sobe o som da tela que sai baixo demais.
//!
//! O Windows entrega o som de cada programa já com o volume que a pessoa pôs nele, mas antes do
//! volume geral. Quem deixa os programas baixos e o fone alto ouve bem, e a galera não ouve nada
//! (25/12/2026: a tela de um amigo chegava uns 25 dB abaixo do normal).
//!
//! Só sobe, nunca baixa. O ganho sai da parte alta dos últimos segundos **com som**, e não do
//! maior pico: na v0.2.1, uma notificação de 1 s deixava o jogo mudo por mais de 2 minutos. Um som
//! alto derruba o ganho só enquanto dura.

use std::collections::VecDeque;

use crate::{
    level::{power, ramp, repair, to_db, Limiter, Meter},
    pcm::{CHANNELS, CHUNK_FRAMES, RATE},
};

/// Onde a parte alta do som deve ficar, em dB.
const TARGET: f32 = -30.0;
/// O máximo que sobe.
const MOST: f32 = 36.0;
/// O máximo que sobe quando, há pouco, o som estava num volume bom: aí é só uma cena quieta.
const SCENE: f32 = 20.0;
/// Mais baixo que isto pode ser chiado: não conta pra subir.
const FLOOR: f32 = -75.0;
/// Por causa do ganho, a média de 0,2 s nunca passa disto, nem um pedaço passa do outro.
const LOUD: f32 = -24.0;
const LOUDEST: f32 = -20.0;

const CHUNKS_PER_SECOND: usize = RATE as usize / CHUNK_FRAMES;
/// O ganho sobe no máximo 12 dB por segundo. Pra descer, não espera.
const RISE: f32 = 12.0 / CHUNKS_PER_SECOND as f32;

/// As contas andam em blocos de meio segundo.
const BLOCK: usize = CHUNKS_PER_SECOND / 2;
/// O que conta como agora (10 s de som) e como há pouco (3 min de som).
const NOW: usize = 20;
const LATELY: usize = 360;

/// Abaixo disto a galera quase não ouve, mesmo com o ganho.
const FAINT: f32 = -50.0;
/// Abaixo disto não há nada tocando.
const NOTHING: f32 = -90.0;
/// Quantos blocos fracos até avisar, e quantos sem nenhum até tirar o aviso.
const PATIENCE: usize = 40;
const RELIEF: usize = 20;
/// Som de verdade varia. O que fica parado nesta faixa é chiado de aparelho.
const STEADY: f32 = 3.0;

/// De quanto em quanto tempo contar as alturas pro registro: 10 s.
const REPORT: usize = 20;

/// O que aconteceu, quando há o que contar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum News {
    /// A galera quase não ouve, ou voltou a ouvir.
    Faint(bool),
    /// As alturas médias dos últimos 10 s, em dB: o que o Windows deu e o que saiu.
    Levels { got: f32, sent: f32 },
}

pub(crate) struct Boost {
    meter: Meter,
    /// Quanto está subindo, em dB.
    gain: f32,
    /// Quanto o passado deixa subir.
    allowed: f32,
    limiter: Limiter,
    /// A altura de cada bloco com som, do mais antigo pro mais novo.
    past: VecDeque<f32>,
    sorted: Vec<f32>,
    /// O bloco de agora: pedaços, o que entrou e o que saiu.
    chunks: usize,
    got: f32,
    sent: f32,
    judge: Judge,
    /// Pro registro.
    blocks: usize,
    total: (f32, f32),
}

impl Boost {
    pub fn new() -> Self {
        Self {
            // 0,2 s de som em estéreo.
            meter: Meter::new(0.2 * CHANNELS as f32),
            gain: 0.0,
            allowed: 0.0,
            limiter: Limiter::new(CHANNELS, 0.98),
            past: VecDeque::with_capacity(LATELY + 1),
            sorted: Vec::with_capacity(LATELY + 1),
            chunks: 0,
            got: 0.0,
            sent: 0.0,
            judge: Judge::default(),
            blocks: 0,
            total: (0.0, 0.0),
        }
    }

    /// Trata um pedaço de 20 ms.
    pub fn process(&mut self, samples: &mut [f32], mut tell: impl FnMut(News)) {
        repair(samples);
        let now = self.meter.push(samples);
        let got = power(samples);
        let room = (LOUD - now).min(LOUDEST - to_db(got)).max(0.0);
        let next = self.allowed.min(room).min(self.gain + RISE);
        // Descendo, em 2 ms, e já de perto: com o ganho de antes, o começo de um susto
        // sairia no máximo. Subindo, no pedaço todo.
        let over = if next < self.gain { 96 } else { CHUNK_FRAMES };
        let from = self.gain.min(next + 3.0);
        ramp(samples, CHANNELS, times(from), times(next), over);
        self.gain = next;
        self.limiter.process(samples);

        self.got += got / BLOCK as f32;
        self.sent += power(samples) / BLOCK as f32;
        self.chunks += 1;
        if self.chunks == BLOCK {
            self.chunks = 0;
            let (got, sent) = (
                std::mem::take(&mut self.got),
                std::mem::take(&mut self.sent),
            );
            self.block(got, sent, &mut tell);
        }
    }

    fn block(&mut self, got: f32, sent: f32, tell: &mut impl FnMut(News)) {
        let height = to_db(got);
        if height > FLOOR {
            if self.past.len() == LATELY {
                self.past.pop_front();
            }
            self.past.push_back(height);
            let (now, lately) = (self.high(NOW), self.high(LATELY));
            let scene = (TARGET - lately).max(0.0) + SCENE;
            self.allowed = (TARGET - now).clamp(0.0, MOST.min(scene));
        }
        if let Some(faint) = self.judge.block(height, to_db(sent)) {
            tell(News::Faint(faint));
        }
        self.total.0 += got / REPORT as f32;
        self.total.1 += sent / REPORT as f32;
        self.blocks += 1;
        if self.blocks == REPORT {
            self.blocks = 0;
            let (got, sent) = std::mem::take(&mut self.total);
            let (got, sent) = (to_db(got), to_db(sent));
            tell(News::Levels { got, sent });
        }
    }

    /// A altura que só um quinto dos últimos `count` blocos passa.
    fn high(&mut self, count: usize) -> f32 {
        self.sorted.clear();
        self.sorted.extend(self.past.iter().rev().take(count));
        self.sorted.sort_unstable_by(f32::total_cmp);
        let last = self.sorted.len().saturating_sub(1);
        self.sorted.get(last * 4 / 5).copied().unwrap_or(TARGET)
    }
}

/// Decide se a galera está quase sem ouvir, pelo que **sai**.
#[derive(Default)]
struct Judge {
    faint: usize,
    fine: usize,
    /// O mais baixo e o mais alto dos blocos fracos.
    range: Option<(f32, f32)>,
    told: bool,
}

impl Judge {
    fn block(&mut self, got: f32, sent: f32) -> Option<bool> {
        if got < NOTHING || sent > FAINT {
            self.fine += 1;
            if self.fine >= RELIEF {
                (self.faint, self.range) = (0, None);
                return std::mem::take(&mut self.told).then_some(false);
            }
            return None;
        }
        self.fine = 0;
        self.faint += 1;
        let (low, high) = self.range.unwrap_or((got, got));
        let (low, high) = (low.min(got), high.max(got));
        self.range = Some((low, high));
        if self.told || self.faint < PATIENCE || high - low < STEADY {
            return None;
        }
        self.told = true;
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

    struct Played {
        /// A média que saiu em cada segundo, em dB.
        out: Vec<f32>,
        peak: f32,
        faint: Vec<bool>,
        levels: Vec<(f32, f32)>,
    }

    impl Played {
        fn last(&self) -> f32 {
            *self.out.last().unwrap()
        }
    }

    /// Toca um tom que balança em volta desta média, como um som de verdade.
    fn play(boost: &mut Boost, db: f32, seconds: usize) -> Played {
        sway(boost, db, 2.5, seconds)
    }

    fn sway(boost: &mut Boost, db: f32, swing: f32, seconds: usize) -> Played {
        let (mut out, mut peak) = (Vec::new(), 0f32);
        let (mut faint, mut levels) = (Vec::new(), Vec::new());
        for second in 0..seconds {
            let turn = [0.0, swing, 0.0, -swing][second % 4];
            let height = times(db + turn) * 2f32.sqrt();
            let mut sum = 0.0;
            for chunk in 0..CHUNKS_PER_SECOND {
                let mut samples: Vec<f32> = (0..CHUNK_FRAMES)
                    .flat_map(|i| {
                        let t = (chunk * CHUNK_FRAMES + i) as f32 / RATE as f32;
                        [height * (t * 440.0 * std::f32::consts::TAU).sin(); CHANNELS]
                    })
                    .collect();
                boost.process(&mut samples, |news| match news {
                    News::Faint(now) => faint.push(now),
                    News::Levels { got, sent } => levels.push((got, sent)),
                });
                peak = samples.iter().fold(peak, |p, s| p.max(s.abs()));
                sum += power(&samples) / CHUNKS_PER_SECOND as f32;
            }
            out.push(to_db(sum));
        }
        Played {
            out,
            peak,
            faint,
            levels,
        }
    }

    #[test]
    fn o_som_baixo_chega_num_volume_bom_em_poucos_segundos() {
        let played = play(&mut Boost::new(), -61.0, 60);
        assert!(played.out[5..].iter().all(|db| (-37.0..-26.0).contains(db)));
        assert!(played.peak < 0.12);
        assert!(played.faint.is_empty(), "a galera está ouvindo bem");
        let (got, sent) = played.levels[3];
        assert!((got + 61.0).abs() < 2.0 && sent > -34.0, "{got} {sent}");
    }

    #[test]
    fn quem_ja_esta_num_volume_bom_sai_igual() {
        for db in [-27.0, -20.0, -6.0] {
            let out = play(&mut Boost::new(), db, 5).out[4];
            assert!((out - db).abs() < 0.2, "{db} virou {out}");
        }
    }

    /// O defeito da v0.2.1.
    #[test]
    fn uma_notificacao_nao_deixa_o_jogo_mudo() {
        let mut boost = Boost::new();
        play(&mut boost, -65.0, 30);
        for _ in 0..5 {
            let ding = sway(&mut boost, -20.0, 0.0, 1);
            assert!((ding.last() + 20.0).abs() < 0.5, "{}", ding.last());
            let after = play(&mut boost, -65.0, 20);
            assert!(
                after.out[6..].iter().all(|db| *db > -40.0),
                "{:?}",
                after.out
            );
            assert!(after.faint.is_empty());
        }
    }

    #[test]
    fn um_susto_depois_do_som_baixo_nao_sai_mais_alto_que_ele_mesmo() {
        let mut boost = Boost::new();
        play(&mut boost, -58.0, 10);
        let scare = sway(&mut boost, -10.0, 0.0, 1);
        assert!(scare.peak <= times(-10.0) * 2f32.sqrt() * 1.6);
        assert!((scare.last() + 10.0).abs() < 0.5, "{}", scare.last());
    }

    #[test]
    fn uma_cena_quieta_sobe_so_ate_a_metade_e_a_fala_volta_sem_susto() {
        let mut boost = Boost::new();
        play(&mut boost, -30.0, 120);
        let quiet = play(&mut boost, -62.0, 60);
        assert!(
            quiet.last() > -48.0 && quiet.last() < -36.0,
            "{}",
            quiet.last()
        );
        assert!(quiet.faint.is_empty());
        let speech = play(&mut boost, -30.0, 10);
        assert!(speech.out.iter().all(|db| *db < -22.0), "{:?}", speech.out);
    }

    #[test]
    fn de_um_video_alto_pra_um_jogo_baixo_a_galera_continua_ouvindo() {
        let mut boost = Boost::new();
        play(&mut boost, -25.0, 120);
        let game = play(&mut boost, -65.0, 60);
        assert!(
            game.out[14..].iter().all(|db| *db > -50.0),
            "{:?}",
            game.out
        );
    }

    #[test]
    fn silencio_e_chiado_nao_sobem_nem_avisam() {
        let mut boost = Boost::new();
        for _ in 0..CHUNKS_PER_SECOND * 60 {
            let mut samples = vec![0.0; CHUNK_FRAMES * CHANNELS];
            boost.process(&mut samples, |news| {
                assert!(matches!(news, News::Levels { .. }), "{news:?}");
            });
            assert!(samples.iter().all(|s| *s == 0.0));
        }
        let hiss = sway(&mut boost, -80.0, 0.5, 60);
        assert!((hiss.last() + 80.0).abs() < 1.0, "{}", hiss.last());
        assert!(hiss.faint.is_empty());
    }

    #[test]
    fn som_quase_mudo_avisa_uma_vez_e_o_aviso_sai_quando_melhora_ou_para() {
        let mut boost = Boost::new();
        assert!(play(&mut boost, -82.0, 15).faint.is_empty());
        assert_eq!(play(&mut boost, -82.0, 40).faint, [true]);
        assert_eq!(play(&mut boost, -40.0, 15).faint, [false]);
        assert_eq!(play(&mut boost, -82.0, 40).faint, [true]);
        // O programa parou de tocar.
        assert_eq!(play(&mut boost, -120.0, 15).faint, [false]);
    }

    #[test]
    fn um_numero_estragado_nao_deixa_o_som_mudo_pra_sempre() {
        let mut boost = Boost::new();
        let mut bad = vec![f32::NAN; CHUNK_FRAMES * CHANNELS];
        boost.process(&mut bad, |_| {});
        assert!(bad.iter().all(|s| s.is_finite()));
        assert!(play(&mut boost, -58.0, 10).last() > -37.0);
    }
}
