//! Som gerado, nada tocado: voz, jogo e música de mentira.

use super::*;

/// Um sorteio que sai sempre igual.
pub(crate) struct Dice(pub(crate) u64);

impl Dice {
    pub(crate) fn next(&mut self) -> f32 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1 << 24) as f32
    }

    pub(crate) fn between(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.next()
    }
}

/// Um filtro que ressoa numa nota, como a boca.
struct Resonance {
    a: f32,
    b: f32,
    gain: f32,
    last: [f32; 2],
}

impl Resonance {
    fn new(hz: f32, width: f32) -> Self {
        let r = (-PI * width / RATE as f32).exp();
        Self {
            a: 2.0 * r * (TAU * hz / RATE as f32).cos(),
            b: -r * r,
            gain: 1.0 - r,
            last: [0.0; 2],
        }
    }

    fn run(&mut self, input: f32) -> f32 {
        let out = input * self.gain + self.a * self.last[0] + self.b * self.last[1];
        self.last = [out, self.last[0]];
        out
    }
}

pub(crate) fn to_level(mut samples: Vec<f32>, db: f32) -> Vec<f32> {
    let now = crate::level::power(&samples).max(1e-12).sqrt();
    let gain = 10_f32.powf(db / 20.0) / now;
    samples.iter_mut().for_each(|s| *s *= gain);
    samples
}

/// Alguém falando: sílabas de vogais com tom que varia, chiados e pausas.
pub(crate) fn speech(seed: u64, seconds: usize, db: f32) -> Vec<f32> {
    let mut dice = Dice(seed * 7_919 + 1);
    let pitch = dice.between(90.0, 230.0);
    let total = seconds * RATE as usize;
    let mut out = Vec::with_capacity(total + RATE as usize);
    while out.len() < total {
        if dice.next() < 0.12 {
            let pause = dice.between(0.2, 0.9) * RATE as f32;
            out.resize(out.len() + pause as usize, 0.0);
        }
        if dice.next() < 0.4 {
            let count = (dice.between(0.04, 0.11) * RATE as f32) as usize;
            let mut hiss = Resonance::new(dice.between(2_500.0, 6_000.0), 1_500.0);
            out.extend((0..count).map(|i| {
                let shape = (PI * i as f32 / count as f32).sin();
                hiss.run(dice.between(-1.0, 1.0)) * shape * 1.5
            }));
        }
        let count = (dice.between(0.09, 0.28) * RATE as f32) as usize;
        let mut mouth = [
            Resonance::new(dice.between(280.0, 850.0), 90.0),
            Resonance::new(dice.between(900.0, 2_300.0), 120.0),
            Resonance::new(dice.between(2_300.0, 3_200.0), 180.0),
        ];
        let (from, to) = (dice.between(0.85, 1.2), dice.between(0.85, 1.2));
        let mut phase = 0.0;
        for i in 0..count {
            let part = i as f32 / count as f32;
            phase += pitch * (from + (to - from) * part) / RATE as f32;
            let mut pulse = dice.between(-0.02, 0.02);
            if phase >= 1.0 {
                phase -= 1.0;
                pulse += 1.0;
            }
            let shape = (PI * part).sin().sqrt();
            out.push(mouth.iter_mut().map(|m| m.run(pulse)).sum::<f32>() * shape);
        }
    }
    out.truncate(total);
    to_level(out, db)
}

/// Um jogo: motor, tiros, explosões, passos no ritmo e música.
pub(crate) fn game(seed: u64, seconds: usize, db: f32) -> Vec<f32> {
    let mut dice = Dice(seed * 104_729 + 3);
    let total = seconds * RATE as usize;
    let mut out = music(seed + 50, seconds, -20.0);
    let mut rumble = Resonance::new(90.0, 60.0);
    for sample in &mut out {
        *sample += rumble.run(dice.between(-1.0, 1.0)) * 0.6;
    }
    let mut at = 0;
    while at < total {
        let (secs, hz) = if dice.next() < 0.7 {
            (dice.between(0.03, 0.12), dice.between(800.0, 4_000.0))
        } else {
            (dice.between(0.4, 1.5), dice.between(80.0, 500.0))
        };
        let count = (secs * RATE as f32) as usize;
        let mut body = Resonance::new(hz, hz);
        for i in 0..count.min(total - at) {
            let shape = (-5.0 * i as f32 / count as f32).exp();
            out[at + i] += body.run(dice.between(-1.0, 1.0)) * shape * 2.0;
        }
        at += (dice.between(0.08, 0.7) * RATE as f32) as usize;
    }
    to_level(out, db)
}

/// Acordes com harmônicos e uma batida.
fn music(seed: u64, seconds: usize, db: f32) -> Vec<f32> {
    let mut dice = Dice(seed * 15_485_863 + 5);
    let beat = (dice.between(0.35, 0.6) * RATE as f32) as usize;
    let mut out = vec![0.0; seconds * RATE as usize];
    for (n, bar) in out.chunks_mut(beat).enumerate() {
        let notes: Vec<f32> = (0..4)
            .map(|_| 110.0 * 2_f32.powf((dice.between(0.0, 30.0)).floor() / 12.0))
            .collect();
        for (i, sample) in bar.iter_mut().enumerate() {
            let t = i as f32 / RATE as f32;
            let shape = (-3.0 * t).exp();
            for hz in &notes {
                for harmonic in 1..6 {
                    let h = harmonic as f32;
                    *sample += (TAU * hz * h * t).sin() * shape / h / 4.0;
                }
            }
            if n % 2 == 0 {
                *sample += dice.between(-1.0, 1.0) * (-40.0 * t).exp();
            }
        }
    }
    to_level(out, db)
}

fn add(to: &mut [f32], from: &[f32], delay_ms: i64, gain_db: f32) {
    let gain = 10_f32.powf(gain_db / 20.0);
    let delay = delay_ms * 48;
    for (i, sample) in to.iter_mut().enumerate() {
        let at = i as i64 - delay;
        if let Some(from) = usize::try_from(at).ok().and_then(|at| from.get(at)) {
            *sample += from * gain;
        }
    }
}

/// Passa tudo em pedaços de 20 ms, como na chamada. Devolve em quantos segundos deu o
/// alarme, com que atraso, e a maior nota.
fn run(voices: &[f32], screen: &[f32]) -> (Option<(f32, i32)>, f32) {
    let (mut watch, mut best) = (Watch::new(), 0.0_f32);
    let mut alarm = None;
    for (i, (voice, screen)) in voices.chunks(960).zip(screen.chunks(960)).enumerate() {
        let at = 5_000_000 + i as u64 * 20_000;
        watch.voices(voice, at);
        if let Some(leak) = watch.screen(screen, at) {
            alarm.get_or_insert(((i + 1) as f32 * 0.02, leak.delay_ms));
        }
        best = best.max(watch.best().score);
    }
    (alarm, best)
}

#[test]
fn a_transformada_vai_e_volta() {
    let mut dice = Dice(9);
    let sound: Vec<f32> = (0..256).map(|_| dice.between(-1.0, 1.0)).collect();
    let (mut re, mut im) = (sound.clone(), vec![0.0; 256]);
    let fourier = Fourier::new(256);
    fourier.run(&mut re, &mut im);
    let sum: f32 = sound.iter().sum();
    assert!((re[0] - sum).abs() < 1e-3);
    fourier.run(&mut im, &mut re);
    for (back, sound) in re.iter().zip(&sound) {
        assert!((back / 256.0 - sound).abs() < 1e-4);
    }
}

/// A mesma voz por outro caminho: outro relógio, outro timbre e um pouco estourada.
fn mangle(voices: &[f32]) -> Vec<f32> {
    let mut box_sound = Resonance::new(1_000.0, 2_500.0);
    (0..voices.len())
        .map(|i| {
            let at = i as f64 * 1.0001;
            let (first, part) = (at as usize, at.fract() as f32);
            let get = |i: usize| voices.get(i).copied().unwrap_or(0.0);
            let sample = get(first) + (get(first + 1) - get(first)) * part;
            (box_sound.run(sample) * 8.0).tanh()
        })
        .collect()
}

#[test]
fn acha_a_voz_no_meio_do_jogo_com_o_atraso_certo() {
    for (seed, delay, loud) in [
        (1, 35, 0.0),
        (2, 310, -12.0),
        (3, -90, -24.0),
        (4, 580, -24.0),
    ] {
        let voices = speech(seed, 12, -26.0);
        let mut screen = game(seed + 100, 12, -26.0);
        add(&mut screen, &voices, delay, loud);
        let (alarm, best) = run(&voices, &screen);
        let (at, found) = alarm.unwrap_or_else(|| panic!("não achou a {loud} dB: {best}"));
        assert!(at < 9.0, "demorou {at} s");
        assert!(
            (i64::from(found) - delay).abs() <= 2,
            "{found} e não {delay}"
        );
    }
}

#[test]
fn acha_a_voz_que_passou_por_um_mixer() {
    let voices = speech(5, 15, -26.0);
    let mut screen = music(105, 15, -26.0);
    add(&mut screen, &to_level(mangle(&voices), -26.0), 90, -12.0);
    assert!(run(&voices, &screen).0.is_some());
}

#[test]
fn jogo_musica_e_outra_conversa_nao_dao_alarme() {
    let voices = speech(6, 40, -26.0);
    for screen in [
        game(206, 40, -20.0),
        music(306, 40, -20.0),
        speech(406, 40, -26.0),
        vec![0.0; 40 * RATE as usize],
    ] {
        let (alarm, best) = run(&voices, &screen);
        assert!(alarm.is_none() && best < ALARM * 0.8, "{best}");
    }
}

/// Um amigo assiste na caixa de som: o som da nossa tela volta na voz dele, depois. Não é
/// a voz dele na nossa tela.
#[test]
fn amigo_que_assiste_na_caixa_de_som_nao_da_alarme() {
    std::thread::scope(|scope| {
        for (n, delay) in [160, 200, 260, 320, 380].into_iter().enumerate() {
            for make in [game, music, speech] {
                scope.spawn(move || {
                    let seed = n as u64 + 11;
                    let screen = make(seed + 500, 20, -22.0);
                    for friend in [speech(seed, 20, -26.0), vec![0.0; screen.len()]] {
                        let mut voices = friend;
                        add(&mut voices, &screen, delay, -14.0);
                        let (alarm, _) = run(&voices, &screen);
                        assert!(alarm.is_none(), "{delay} ms: {alarm:?}");
                    }
                });
            }
        }
    });
}

/// E se a voz dele vazar mesmo, o eco da nossa tela não esconde.
#[test]
fn vazamento_com_o_amigo_na_caixa_de_som_tambem_e_achado() {
    for (seed, loud) in [(21, 0.0), (22, -12.0)] {
        let game = game(seed + 500, 20, -26.0);
        let friend = speech(seed, 20, -26.0);
        // O que ele manda já tem o nosso jogo; o que capturamos tem o que ele mandou.
        let mut voices = friend.clone();
        add(&mut voices, &game, 260, -20.0);
        let mut screen = game;
        add(&mut screen, &voices, 90, loud);
        let (alarm, best) = run(&voices, &screen);
        let (seconds, delay) = alarm.unwrap_or_else(|| panic!("{loud} dB: {best}"));
        println!("{loud} dB: {seconds:.1} s, {delay} ms");
        assert!((delay - 90).abs() <= 2);
    }
}

#[test]
fn estalos_ao_mesmo_tempo_uma_vez_so_sao_coincidencia() {
    let mut voices = speech(7, 10, -26.0);
    let mut screen = game(107, 10, -26.0);
    // Uma batida na mesa que os dois lados ouviram, uma vez só.
    let mut dice = Dice(3);
    for i in 0..4_800 {
        let knock = dice.between(-0.9, 0.9);
        voices[200_000 + i] += knock;
        screen[204_800 + i] += knock;
    }
    let (alarm, best) = run(&voices, &screen);
    assert!(alarm.is_none(), "{best}");
}

/// Imprime a tabela do relatório: `--release -- --ignored --nocapture tabela`.
#[test]
#[ignore = "demora uns minutos; só imprime os números, sem tocar nada"]
fn tabela() {
    let seconds = 40;
    let row = |name: &str, change: &dyn Fn(&[f32]) -> Vec<f32>, loud: f32| {
        let mut line = String::new();
        for seed in 1..=8 {
            let voices = speech(seed, seconds, -26.0);
            let mut screen = game(seed + 100, seconds, -26.0);
            let delay = [35, 120, 310, -60, 5, 580, 80, -90][seed as usize - 1];
            add(&mut screen, &change(&voices), delay, loud);
            let (alarm, best) = run(&voices, &screen);
            line += &match alarm {
                Some((at, _)) => format!(" {at:5.1}s"),
                None => format!(" ({best:4.1})"),
            };
        }
        println!("{name} {loud:4} dB sobre o jogo:{line}");
    };
    for loud in [0.0, -12.0, -24.0, -30.0, -36.0, -42.0] {
        row("voz", &<[f32]>::to_vec, loud);
    }
    for loud in [0.0, -12.0, -24.0, -30.0] {
        row("voz mexida", &|v| to_level(mangle(v), -26.0), loud);
    }
    for (name, make) in [
        ("jogo", game as fn(u64, usize, f32) -> Vec<f32>),
        ("música", music),
        ("conversa", speech),
    ] {
        let mut best: Vec<f32> = (1..=40)
            .map(|seed| {
                let voices = speech(seed, 90, -26.0);
                run(&voices, &make(seed + 200, 90, -22.0)).1
            })
            .collect();
        best.sort_by(|a, b| b.total_cmp(a));
        println!(
            "sem vazamento, {name}, 60 min: maiores notas {:.1?}",
            &best[..5]
        );
    }
}
