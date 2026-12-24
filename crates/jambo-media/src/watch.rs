//! O vigia: a voz da galera está indo junto no som da tela?
//!
//! Tirar o próprio app da captura não basta: um mixer virtual (Voicemeeter, Sonar) ou outra
//! cópia do app aberta tocam a mesma voz por outro caminho. O vigia compara o que foi
//! capturado com as vozes que saíram daqui, sem saber o atraso nem o volume.
//!
//! A cada segundo com voz, ele desliza uma contra a outra e mede o quanto combinam em cada
//! atraso. O jogo por cima só atrapalha a conta. Uma batida só pode ser coincidência (dois
//! estalos), então o que conta é o **mesmo atraso** combinando em vários segundos.
//!
//! Não roda na thread do som.

use std::f32::consts::{PI, TAU};

use crate::pcm::RATE;

/// Amostras por segundo da comparação. A voz cabe, e a conta fica leve.
const SLOW: usize = 8_000;
/// Uma amostra a cada tantas das originais.
const EVERY: usize = RATE as usize / SLOW;

/// Quanto de voz se compara por vez: 1,024 s.
const WINDOW: usize = 8_192;
const SIZE: usize = WINDOW * 2;
/// Compara desde 0,4 s antes da nossa voz até 0,6 s depois.
const BEFORE: usize = SLOW * 2 / 5;
/// O vazamento vem no máximo 0,1 s antes dela (outra cópia do app, com a fila menor). Mais
/// cedo que isso é o contrário: o som da nossa tela voltando pelo microfone de um amigo que
/// assiste na caixa de som.
const FIRST: usize = BEFORE - SLOW / 10;
/// Quanto precisa combinar pra dizer que é a nossa tela voltando.
const RETURNED: f32 = 5.0;

/// A faixa comparada, em Hz.
const BAND: (usize, usize) = (200, 3_600);

/// Voz mais baixa que isto (−60 dB) não diz nada.
const VOICE_ACTIVE: f32 = 1e-6;
/// Captura tão baixa (−90 dB) é silêncio: não há o que vazar.
const SCREEN_ACTIVE: f32 = 1e-9;

/// O mesmo atraso pode variar isto (0,5 ms) de um segundo pro outro.
const WOBBLE: usize = 4;

/// Quanto do que já se viu vale depois de mais um segundo de voz.
const MEMORY: f32 = 0.85;
/// O que som sem relação nenhuma raramente passa, e o máximo que um segundo pode somar.
const CHANCE: f32 = 2.5;
const MOST: f32 = 8.0;
/// Daqui pra cima, é vazamento: pelo menos três segundos de voz no mesmo atraso. Em 3 horas
/// de jogo, música e conversa gerados, sem vazamento, a maior nota foi 11,6.
pub const ALARM: f32 = 18.0;

/// Um buraco maior que isto (40 ms) numa das trilhas é preenchido com silêncio...
const HOLE: i64 = 320;
/// ...e maior que isto (2 s), ou pra trás, recomeça a comparação.
const BREAK: i64 = 2 * SLOW as i64;

/// A voz foi achada no som da tela.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Leak {
    /// Quanto depois da nossa voz ela aparece, em milissegundos.
    pub delay_ms: i32,
    /// O quanto combinou. Acima de [`ALARM`] é vazamento.
    pub score: f32,
}

pub struct Watch {
    voices: Track,
    screen: Track,
    fourier: Fourier,
    re: Box<[f32]>,
    im: Box<[f32]>,
    /// O quanto cada atraso combinou até agora.
    scores: Box<[f32]>,
}

impl Default for Watch {
    fn default() -> Self {
        Self::new()
    }
}

impl Watch {
    pub fn new() -> Self {
        Self {
            voices: Track::new(),
            screen: Track::new(),
            fourier: Fourier::new(SIZE),
            re: vec![0.0; SIZE].into(),
            im: vec![0.0; SIZE].into(),
            scores: vec![0.0; WINDOW].into(),
        }
    }

    /// As vozes que saíram daqui, em mono a 48 kHz, e a hora em microssegundos.
    pub fn voices(&mut self, samples: &[f32], at: u64) {
        if !self.voices.push(samples, at) {
            self.screen.clear();
        }
    }

    /// O que a captura da tela trouxe, também em mono. Diz se achou a voz no meio.
    pub fn screen(&mut self, samples: &[f32], at: u64) -> Option<Leak> {
        if !self.screen.push(samples, at) {
            self.voices.clear();
        }
        let mut found = None;
        while let Some((voice, screen)) = self.next_window() {
            found = self.compare(voice, screen).or(found);
            self.voices.drop_first(voice + WINDOW);
        }
        found
    }

    /// O melhor resultado até agora, pro registro.
    pub fn best(&self) -> Leak {
        let (at, score) =
            self.scores
                .iter()
                .enumerate()
                .skip(FIRST)
                .fold(
                    (0, 0.0),
                    |best, (i, s)| if *s > best.1 { (i, *s) } else { best },
                );
        Leak {
            delay_ms: (at as i32 - BEFORE as i32) * 1_000 / SLOW as i32,
            score,
        }
    }

    /// Onde começam, em cada trilha, a próxima voz a comparar e a captura em volta dela.
    fn next_window(&mut self) -> Option<(usize, usize)> {
        // A captura guarda só o que ainda serve; sem voz nenhuma, um tanto fixo.
        if self.voices.start.is_none() {
            let extra = self.screen.samples.len().saturating_sub(SIZE);
            self.screen.drop_first(extra);
            return None;
        }
        let (voice, screen) = (self.voices.start?, self.screen.start?);
        // A captura começou depois: a voz de antes não tem par.
        let begin = voice.max(screen + BEFORE as i64);
        self.screen
            .drop_first((begin - BEFORE as i64 - screen) as usize);
        self.voices.drop_first((begin - voice) as usize);
        let ready = self.voices.samples.len() >= WINDOW && self.screen.samples.len() >= SIZE;
        if self.screen.samples.len() > SIZE * 4 {
            // A saída de som parou, e não vem mais voz.
            self.voices.clear();
            self.screen.clear();
            return None;
        }
        ready.then_some((0, 0))
    }

    fn compare(&mut self, voice: usize, screen: usize) -> Option<Leak> {
        let voice = &self.voices.samples[voice..voice + WINDOW];
        let screen = &self.screen.samples[screen..screen + SIZE];
        if crate::level::power(voice) < VOICE_ACTIVE {
            return None;
        }
        if crate::level::power(screen) < SCREEN_ACTIVE {
            self.scores.iter_mut().for_each(|s| *s *= MEMORY);
            return None;
        }
        // Dois sinais reais numa transformada só: um em cada parte.
        self.re[..WINDOW].copy_from_slice(voice);
        self.re[WINDOW..].fill(0.0);
        self.im.copy_from_slice(screen);
        self.fourier.run(&mut self.re, &mut self.im);
        let weights = self.cross();
        self.fourier.run(&mut self.im, &mut self.re);
        if weights <= 0.0 {
            return None;
        }
        // Agora `re` tem o quanto combina em cada atraso. Sem relação, é um sorteio de
        // média 0 e desvio 1.
        let scale = 1.0 / (2.0 * weights).sqrt();
        // Se ela volta, uma música que se repete combina também nos atrasos de vazamento, só
        // que menos. Esse segundo não diz nada.
        let strongest = |lags: &[f32]| lags.iter().fold(0.0_f32, |m, s| m.max(*s)) * scale;
        let (ours, leaked) = self.re[..WINDOW].split_at(FIRST);
        let returned = strongest(ours);
        if returned > RETURNED && returned > strongest(leaked) * 0.8 {
            return None;
        }
        for (lag, score) in self.scores.iter_mut().enumerate() {
            let around = lag.saturating_sub(WOBBLE)..(lag + WOBBLE + 1).min(WINDOW);
            let best = self.re[around].iter().fold(f32::MIN, |m, s| m.max(*s));
            *score = *score * MEMORY + (best * scale - CHANCE).clamp(-MOST, MOST);
        }
        let best = self.best();
        (best.score >= ALARM).then_some(best)
    }

    /// Troca os dois espectros pelo cruzamento deles, só na faixa da voz. O volume da
    /// captura não conta, só o encaixe: assim uma nota ou uma explosão alta não domina.
    /// Devolve a soma dos pesos ao quadrado.
    fn cross(&mut self) -> f32 {
        let (first, last) = (BAND.0 * SIZE / SLOW, BAND.1 * SIZE / SLOW);
        let mut weights = 0.0;
        for k in 0..=SIZE / 2 {
            let mirror = (SIZE - k) % SIZE;
            let (a, b) = (self.re[k], self.im[k]);
            let (c, d) = (self.re[mirror], self.im[mirror]);
            let (mut re, mut im) = (0.0, 0.0);
            if (first..=last).contains(&k) {
                let voice = ((a + c) / 2.0, (b - d) / 2.0);
                let screen = ((b + d) / 2.0, (c - a) / 2.0);
                let (loud_voice, loud_screen) = (voice.0.hypot(voice.1), screen.0.hypot(screen.1));
                if loud_voice > 0.0 && loud_screen > 0.0 {
                    let weight = loud_voice.sqrt();
                    let scale = weight / (loud_voice * loud_screen);
                    re = (screen.0 * voice.0 + screen.1 * voice.1) * scale;
                    im = (screen.1 * voice.0 - screen.0 * voice.1) * scale;
                    weights += weight * weight;
                }
            }
            (self.re[k], self.im[k]) = (re, im);
            (self.re[mirror], self.im[mirror]) = (re, -im);
        }
        weights
    }
}

/// Uma das trilhas, já a 8 kHz.
struct Track {
    filter: Vec<f32>,
    /// As últimas amostras originais, pro filtro.
    recent: Vec<f32>,
    /// Quantas originais faltam pra próxima lenta.
    skip: usize,
    samples: Vec<f32>,
    /// A posição da primeira de `samples` na linha do tempo, a 8 kHz.
    start: Option<i64>,
}

impl Track {
    fn new() -> Self {
        // Corta o que não cabe em 8 kHz, que senão voltaria dobrado.
        const TAPS: usize = 48;
        let cut = 3_700.0 / RATE as f32;
        let filter: Vec<f32> = (0..TAPS)
            .map(|i| {
                let x = i as f32 - (TAPS as f32 - 1.0) / 2.0;
                let window = 0.5 - 0.5 * (TAU * (i as f32 + 0.5) / TAPS as f32).cos();
                (TAU * cut * x).sin() / (PI * x) * window
            })
            .collect();
        Self {
            recent: vec![0.0; filter.len()],
            filter,
            skip: 0,
            samples: Vec::new(),
            start: None,
        }
    }

    fn clear(&mut self) {
        self.samples.clear();
        self.start = None;
    }

    fn drop_first(&mut self, count: usize) {
        let count = count.min(self.samples.len());
        self.samples.drain(..count);
        self.start = self.start.map(|start| start + count as i64);
    }

    /// Devolve `false` se a linha do tempo quebrou e a trilha recomeçou.
    fn push(&mut self, samples: &[f32], at: u64) -> bool {
        let at = (at / 1_000 * 8 + at % 1_000 * 8 / 1_000) as i64;
        let mut whole = true;
        if let Some(start) = self.start {
            let hole = at - (start + self.samples.len() as i64);
            if !(-HOLE..=BREAK).contains(&hole) {
                self.clear();
                whole = false;
            } else if hole > HOLE {
                self.samples.resize(self.samples.len() + hole as usize, 0.0);
            }
        }
        self.start.get_or_insert(at);
        for sample in samples {
            self.recent.push(*sample);
            if self.skip > 0 {
                self.skip -= 1;
                continue;
            }
            self.skip = EVERY - 1;
            let last = &self.recent[self.recent.len() - self.filter.len()..];
            let sum = last.iter().zip(&self.filter).map(|(s, f)| s * f).sum();
            self.samples.push(sum);
        }
        let old = self.recent.len() - self.filter.len();
        self.recent.drain(..old);
        whole
    }
}

/// A transformada rápida de Fourier, de tamanho potência de 2.
struct Fourier {
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Fourier {
    fn new(size: usize) -> Self {
        let angle = |i: usize| -TAU * i as f32 / size as f32;
        Self {
            cos: (0..size / 2).map(|i| angle(i).cos()).collect(),
            sin: (0..size / 2).map(|i| angle(i).sin()).collect(),
        }
    }

    /// No lugar. Trocar `re` por `im` na chamada faz a inversa, sem dividir pelo tamanho.
    fn run(&self, re: &mut [f32], im: &mut [f32]) {
        let size = re.len();
        let mut j = 0;
        for i in 1..size {
            let mut bit = size / 2;
            while j & bit != 0 {
                j ^= bit;
                bit /= 2;
            }
            j |= bit;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut half = 1;
        while half < size {
            let step = size / 2 / half;
            for start in (0..size).step_by(half * 2) {
                for k in 0..half {
                    let (c, s) = (self.cos[k * step], self.sin[k * step]);
                    let (a, b) = (start + k, start + k + half);
                    let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                    (re[b], im[b]) = (re[a] - x, im[a] - y);
                    (re[a], im[a]) = (re[a] + x, im[a] + y);
                }
            }
            half *= 2;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
