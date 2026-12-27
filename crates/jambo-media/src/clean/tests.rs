//! A prova do eco numa sala de mentira. Nada toca: a voz de longe sai de uma caixa
//! simulada, bate nas paredes e volta no microfone, às vezes com alguém falando junto.

use super::*;
use crate::{
    level::power,
    watch::tests::{game, speech, Dice},
};

const SECONDS: usize = 16;
/// Os primeiros segundos servem pra ele aprender a sala.
const LEARN: usize = 6;

/// O caminho da caixa até o microfone.
#[derive(Clone, Copy)]
struct Room {
    /// Da hora em que o som sai na caixa até chegar no microfone, em ms.
    delay: f32,
    /// Quanto dura a reverberação, em ms.
    reverb: f32,
    /// Quanto o eco é mais baixo que o som da caixa, em dB.
    loss: f32,
    /// Caixa pequena no talo: distorce.
    distorts: bool,
    /// Diferença entre os relógios do microfone e da caixa, em partes por milhão.
    drift: f64,
    /// Quanto a referência chega depois da hora dela, em ms, contra o microfone.
    late: usize,
    /// Quanto o atraso pula no meio da chamada, em ms.
    jump: f32,
}

const PLAIN: Room = Room {
    delay: 40.0,
    reverb: 150.0,
    loss: 10.0,
    distorts: false,
    drift: 0.0,
    late: 0,
    jump: 0.0,
};

fn frames(ms: f32) -> f64 {
    f64::from(ms) * f64::from(RATE) / 1_000.0
}

/// O que o microfone pega do que saiu na caixa.
fn echo_of(far: &[f32], room: Room) -> Vec<f32> {
    let mut dice = Dice(77);
    let mut taps = vec![(0.0, 1.0_f32)];
    taps.extend((0..60).map(|_| {
        let at = dice.next() * room.reverb;
        let sign = if dice.next() < 0.5 { -1.0 } else { 1.0 };
        (at, sign * 0.5 * (-5.0 * at / room.reverb).exp())
    }));
    let speaker: Vec<f32> = far
        .iter()
        .map(|s| {
            if room.distorts {
                (s * 5.0).tanh() / 5.0
            } else {
                *s
            }
        })
        .collect();
    let gain = 10_f32.powf(-room.loss / 20.0);
    let mut out = vec![0.0; far.len()];
    for (at, level) in taps {
        for (i, out) in out.iter_mut().enumerate() {
            let jump = if i > far.len() / 2 { room.jump } else { 0.0 };
            let from = i as f64 * (1.0 + room.drift / 1e6) - frames(room.delay + at + jump);
            if from >= 0.0 {
                let (whole, part) = (from as usize, from.fract() as f32);
                if whole + 1 < speaker.len() {
                    *out +=
                        level * gain * (speaker[whole] * (1.0 - part) + speaker[whole + 1] * part);
                }
            }
        }
    }
    out
}

fn mix(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(a, b)| a + b).collect()
}

fn noise(db: f32) -> Vec<f32> {
    let mut dice = Dice(5);
    let gain = 10_f32.powf(db / 20.0) * 1.73;
    (0..SECONDS * RATE as usize)
        .map(|_| dice.between(-gain, gain))
        .collect()
}

/// Passa o microfone pelo cancelador, com a caixa de referência ao lado.
fn cancel(echo: &mut dyn EchoCanceller, mic: &[f32], far: &[f32], late: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(mic.len());
    let block = |samples: &[f32], n: usize| -> Block {
        samples[n * BLOCK..(n + 1) * BLOCK].try_into().unwrap()
    };
    for n in 0..mic.len() / BLOCK {
        if let Some(from) = n.checked_sub(late / 10) {
            echo.reference(&block(far, from), from as u64 * 10_000);
        }
        let mut near = block(mic, n);
        echo.process(&mut near, n as u64 * 10_000);
        out.extend(near);
    }
    out
}

fn db(ratio: f32) -> f32 {
    10.0 * ratio.max(1e-12).log10()
}

fn after(samples: &[f32], from: usize) -> &[f32] {
    &samples[from * RATE as usize..]
}

/// Compara com a mesma voz passada sem eco nenhum, em pedaços de 20 ms em que a pessoa
/// fala: quanto ela mudou de volume (a mediana, em dB), quantos % dos pedaços caíram mais
/// de 10 dB, que é quando a palavra some, e o que sobra que não é ela, em dB.
fn heard(alone: &[f32], out: &[f32]) -> (f32, f32, f32) {
    const PIECE: usize = 2 * BLOCK;
    let floor = power(alone) / 30.0;
    let (mut changes, mut own, mut rest) = (Vec::new(), 0.0, 0.0);
    for (a, o) in alone
        .as_chunks::<PIECE>()
        .0
        .iter()
        .zip(out.as_chunks::<PIECE>().0)
    {
        if power(a) < floor {
            continue;
        }
        changes.push(db(power(o) / power(a)));
        let cross: f32 = a.iter().zip(o).map(|(a, o)| a * o).sum();
        let gain = cross / a.iter().map(|a| a * a).sum::<f32>();
        own += gain * gain * power(a);
        rest += a
            .iter()
            .zip(o)
            .map(|(a, o)| (o - gain * a).powi(2))
            .sum::<f32>()
            / PIECE as f32;
    }
    changes.sort_by(f32::total_cmp);
    let lost = changes.iter().filter(|c| **c < -10.0).count();
    (
        changes[changes.len() / 2],
        100.0 * lost as f32 / changes.len() as f32,
        db(rest / own),
    )
}

/// Quantos dB de eco saem quando só o outro lado fala.
fn echo_removed(room: Room, far: &[f32]) -> f32 {
    let echo = echo_of(far, room);
    let mic = mix(&echo, &noise(-75.0));
    let out = cancel(&mut Echo::new(), &mic, far, room.late);
    // Com pulo no meio, só conta o fim, depois de ele se achar de novo.
    let from = if room.jump == 0.0 { LEARN } else { SECONDS - 4 };
    db(power(after(&mic, from)) / power(after(&out, from)))
}

/// Só o outro lado fala: o eco some, seja qual for a sala.
#[test]
fn o_eco_some_em_todas_as_salas() {
    let far = speech(1, SECONDS, -22.0);
    let cases = [
        ("simples", PLAIN, 45.0),
        ("eco forte", Room { loss: 0.0, ..PLAIN }, 45.0),
        (
            "reverbera 400 ms",
            Room {
                reverb: 400.0,
                ..PLAIN
            },
            30.0,
        ),
        (
            "Bluetooth, 300 ms",
            Room {
                delay: 300.0,
                ..PLAIN
            },
            45.0,
        ),
        (
            "caixa colada",
            Room {
                delay: 5.0,
                ..PLAIN
            },
            45.0,
        ),
        (
            "caixa distorce",
            Room {
                distorts: true,
                loss: 0.0,
                ..PLAIN
            },
            45.0,
        ),
        (
            "relogios 100 ppm",
            Room {
                drift: 100.0,
                ..PLAIN
            },
            45.0,
        ),
        (
            "atraso pula",
            Room {
                jump: 80.0,
                ..PLAIN
            },
            45.0,
        ),
    ];
    std::thread::scope(|scope| {
        for (name, room, least) in cases {
            let far = &far;
            scope.spawn(move || {
                let removed = echo_removed(room, far);
                println!("{name}: tira {removed:.1} dB");
                assert!(removed > least, "{name}: {removed}");
            });
        }
    });
    let music = echo_removed(PLAIN, &game(3, SECONDS, -20.0));
    assert!(music > 25.0, "jogo na caixa: {music}");
}

/// Por que a chamada segura o microfone até saber o que saiu na caixa.
#[test]
fn sem_ouvir_a_caixa_antes_nao_da_pra_tirar_o_eco() {
    let far = speech(1, SECONDS, -22.0);
    assert!(echo_removed(Room { late: 20, ..PLAIN }, &far) > 45.0);
    assert!(echo_removed(Room { late: 60, ..PLAIN }, &far) < 15.0);
}

/// Os dois falando com caixa de som é o caso ruim: o outro some, mas a voz de quem está
/// aqui também perde pedaços. É assim no Chrome também (supor), por ser o mesmo método.
#[test]
fn os_dois_falando_com_caixa() {
    let (far, near) = (speech(1, SECONDS, -22.0), speech(2, SECONDS, -26.0));
    let hiss = noise(-75.0);
    let alone = cancel(
        &mut Echo::new(),
        &mix(&near, &hiss),
        &vec![0.0; far.len()],
        0,
    );
    std::thread::scope(|scope| {
        for (loss, most) in [(10.0, 50.0), (20.0, 30.0), (30.0, 20.0)] {
            let (far, near, hiss, alone) = (&far, &near, &hiss, &alone);
            scope.spawn(move || {
                let echo = echo_of(far, Room { loss, ..PLAIN });
                let out = cancel(&mut Echo::new(), &mix(&mix(&echo, near), hiss), far, 0);
                let (gain, lost, rest) = heard(after(alone, LEARN), after(&out, LEARN));
                println!(
                    "eco {loss} dB abaixo: voz {gain:.1} dB, some {lost:.0}%, resto {rest:.1} dB"
                );
                assert!(lost < most && rest < -6.0);
            });
        }
    });
}

#[test]
fn ganho_aproxima_quem_fala_baixo_de_quem_fala_alto() {
    let through = |db: f32| {
        let (mut gain, mut out) = (AutoGain::new(), speech(2, SECONDS, db));
        for block in out.as_chunks_mut::<BLOCK>().0 {
            gain.process(block);
        }
        assert!(out.iter().all(|s| s.abs() <= 1.0));
        10.0 * power(after(&out, LEARN)).log10()
    };
    let (quiet, loud) = (through(-42.0), through(-20.0));
    println!("baixo sai a {quiet:.1} dB, alto a {loud:.1} dB");
    assert!(quiet > -32.0 && (loud - quiet).abs() < 12.0);
}

/// A voz gerada não serve pra julgar o quanto a fala de gente muda.
#[test]
fn o_ruido_sai() {
    use NoiseMode::{Light, Standard, Strong};
    std::thread::scope(|scope| {
        for (mode, least) in [(Light, 5.0), (Standard, 25.0), (Strong, 25.0)] {
            for loud in [-35.0, -60.0] {
                scope.spawn(move || {
                    let (mut step, hiss) = (Noise::new(), noise(loud));
                    if mode == Strong {
                        wait_for_strong(&mut step);
                    }
                    let mut out = hiss.clone();
                    for block in out.as_chunks_mut::<BLOCK>().0 {
                        step.process(block, mode);
                    }
                    let removed = db(power(after(&hiss, LEARN)) / power(after(&out, LEARN)));
                    println!("{mode:?}, chiado a {loud} dB: tira {removed:.1} dB");
                    assert!(!step.gave_up());
                    assert!(removed > least);
                });
            }
        }
    });
}

fn wait_for_strong(noise: &mut Noise) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        if matches!(noise.strong.state, deep::State::Open(..)) {
            return noise.strong.be_patient();
        }
        assert!(!noise.gave_up() && std::time::Instant::now() < until);
        noise.process(&mut [0.0; BLOCK], NoiseMode::Strong);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Quem tira o mudo conta com isto: nada do que o Forte solta é mais velho que 30 ms.
#[test]
fn o_forte_segura_30_ms() {
    let mut step = Noise::new();
    wait_for_strong(&mut step);
    let voice = speech(2, 4, -26.0);
    let mut out = voice.clone();
    for block in out.as_chunks_mut::<BLOCK>().0 {
        step.process(block, NoiseMode::Strong);
    }
    let alike = |late: usize| -> f32 {
        let pairs = voice.iter().zip(&out[late..]);
        pairs.map(|(a, b)| a * b).sum()
    };
    let most = (0..6 * BLOCK).max_by(|a, b| alike(*a).total_cmp(&alike(*b)));
    let late = most.unwrap();
    println!("o forte atrasa {late} amostras");
    assert!(late.abs_diff(3 * BLOCK) < BLOCK / 4, "{late}");
}

/// Enquanto o forte abre, o normal já vai limpando. Escolher outro jeito esquece o anterior.
#[test]
fn trocar_de_supressor_nunca_deixa_o_ruido_passar() {
    let mut step = Noise::new();
    let hiss = noise(-35.0);
    let mut out = hiss.clone();
    for block in out.as_chunks_mut::<BLOCK>().0 {
        step.process(block, NoiseMode::Strong);
    }
    let removed = db(power(after(&hiss, LEARN)) / power(after(&out, LEARN)));
    println!("do normal pro forte: tira {removed:.1} dB");
    assert!(removed > 15.0);
    step.process(&mut [0.0; BLOCK], NoiseMode::Standard);
    assert!(matches!(step.strong.state, deep::State::Closed) && !step.gave_up());
}

/// Quando o Forte trava, o normal volta a trabalhar, e não pode soltar o fim do que ouviu antes.
#[test]
fn quem_assume_no_lugar_do_forte_comeca_limpo() {
    let mut step = Noise::new();
    wait_for_strong(&mut step);
    let resting = || deep::State::Resting(1_000);
    let open = std::mem::replace(&mut step.strong.state, resting());
    for block in noise(-10.0).as_chunks_mut::<BLOCK>().0.iter_mut().take(50) {
        step.process(block, NoiseMode::Strong);
    }
    step.strong.state = open;
    for _ in 0..20 {
        step.process(&mut [0.0; BLOCK], NoiseMode::Strong);
    }
    assert!(!step.helping);
    step.strong.state = resting();
    let mut block = [0.0; BLOCK];
    step.process(&mut block, NoiseMode::Strong);
    assert!(step.helping);
    assert_eq!(block, [0.0; BLOCK], "sobrou som velho");
}

/// Um microfone ou uma caixa com defeito não pode derrubar o app: a cadeia conserta os
/// números antes de eles chegarem nas bibliotecas.
#[test]
fn som_estragado_nao_derruba() {
    let mut chain = crate::mic::Chain::new(steps());
    let control = crate::mic::MicControl::default();
    control.set_muted(false);
    let voice = speech(2, 3, -26.0);
    chain.look(&control, 0);
    for value in [f32::NAN, f32::INFINITY, -f32::MAX, 1e25, 16.0, 1e-40] {
        for at in [0, u64::MAX, 5] {
            for _ in 0..30 {
                chain.reference(&mut [value; BLOCK], at);
                let mut block = [value; BLOCK];
                chain.process(&mut block, at, &control);
                assert!(block.iter().all(|s| s.abs() <= 1.0), "{value}");
            }
        }
    }
    // E volta a funcionar com som bom.
    let (mut out, mut level) = (Vec::new(), -100.0_f32);
    for (n, block) in voice.as_chunks::<BLOCK>().0.iter().enumerate() {
        let mut block = *block;
        chain.process(&mut block, (n as u64 + 1) * 10_000, &control);
        out.extend(block);
        level = level.max(control.level());
    }
    assert!(power(after(&out, 1)) > 1e-5);
    assert!(level > -50.0, "{level}");
}

/// De fone não há eco nenhum: depois de perceber isso, a voz tem que passar e continuar
/// passando. Com estas duas vozes, um modo da biblioteca calava a pessoa aos 15 segundos.
#[test]
fn de_fone_a_voz_passa_e_nao_some_depois() {
    const LONG: usize = 24;
    let (far, near) = (speech(3, LONG, -22.0), speech(4, LONG, -26.0));
    let quiet = vec![0.0; far.len()];
    let [alone, out] = [&quiet, &far].map(|far| cancel(&mut Echo::new(), &near, far, 0));
    let quarter = LONG / 4 * RATE as usize;
    for part in [2 * quarter..3 * quarter, 3 * quarter..4 * quarter] {
        let (voice, gone, _) = heard(&alone[part.clone()], &out[part]);
        assert!(gone < 8.0, "some {gone}%");
        assert!(voice > -1.0, "voz {voice} dB");
    }
}

/// A comparação com o tira-eco da v0.1.3, que é o do navegador. Os dois recebem os mesmos
/// sons. Quem comanda é `testes/eco-comparado/comparar.mjs`; aqui ficam os sons e a conta.
mod compared {
    use super::*;

    /// Silêncio no começo do arquivo. Meio segundo depois do início toca o apito que diz ao
    /// navegador onde o arquivo está.
    const LEAD: usize = 2 * RATE as usize;
    /// O tamanho dos trechos da conta, em segundos.
    const STEP: usize = 2;

    struct Case {
        name: &'static str,
        /// O eco, se há caixa de som.
        room: Option<Room>,
        /// Se alguém fala aqui.
        talking: bool,
        /// Qual das conversas, de 0 a 2: uma só engana.
        voices: u64,
    }

    impl Case {
        fn file(&self) -> String {
            format!("{}-{}", self.name, self.voices + 1)
        }

        fn far(&self) -> Vec<f32> {
            speech(self.voices * 2 + 1, SECONDS, -22.0)
        }

        fn near(&self) -> Vec<f32> {
            speech(self.voices * 2 + 2, SECONDS, -26.0)
        }

        fn mic(&self) -> Vec<f32> {
            let mut mic = noise(-75.0);
            if let Some(room) = self.room {
                mic = mix(&mic, &echo_of(&self.far(), room));
            }
            if self.talking {
                mic = mix(&mic, &self.near());
            }
            mic
        }

        /// O que sai do nosso. Sem `speaker`, o amigo não fala.
        fn ours(&self, speaker: bool) -> Vec<f32> {
            let far = match speaker {
                true => self.far(),
                false => vec![0.0; SECONDS * RATE as usize],
            };
            cancel(&mut Echo::new(), &self.mic(), &far, 0)
        }
    }

    fn cases() -> Vec<Case> {
        let double = |loss| Some(Room { loss, ..PLAIN });
        let loud = Room {
            loss: 0.0,
            distorts: true,
            ..PLAIN
        };
        let one = |name, room, talking, voices| Case {
            name,
            room,
            talking,
            voices,
        };
        let mut all = vec![
            one("eco-10", double(10.0), false, 0),
            one("eco-0-distorce", Some(loud), false, 0),
            one(
                "eco-reverbera",
                Some(Room {
                    reverb: 400.0,
                    ..PLAIN
                }),
                false,
                0,
            ),
            one("dois-10", double(10.0), true, 0),
            one("dois-30", double(30.0), true, 0),
        ];
        for voices in 0..3 {
            all.push(one("so-eu", None, true, voices));
            all.push(one("fone", None, true, voices));
            all.push(one("dois-20", double(20.0), true, voices));
        }
        all
    }

    fn dir() -> std::path::PathBuf {
        std::env::var("PROVA_ECO")
            .expect("rode pelo comparar.mjs")
            .into()
    }

    fn wav(name: &str, samples: &[f32]) {
        let size = samples.len() as u32 * 2;
        let mut out = Vec::new();
        out.extend(b"RIFF");
        out.extend((36 + size).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16_u32.to_le_bytes());
        out.extend([1, 0, 1, 0]);
        out.extend(RATE.to_le_bytes());
        out.extend((RATE * 2).to_le_bytes());
        out.extend([2, 0, 16, 0]);
        out.extend(b"data");
        out.extend(size.to_le_bytes());
        out.extend(
            samples
                .iter()
                .flat_map(|s| ((s * 32_767.0) as i16).to_le_bytes()),
        );
        std::fs::write(dir().join(format!("{name}.wav")), out).unwrap();
    }

    #[test]
    #[ignore = "é parte de testes/eco-comparado"]
    fn escreve_os_sons() {
        for case in cases() {
            let mut file = vec![0.0; LEAD];
            for i in 0..RATE as usize / 10 {
                let t = i as f32 / RATE as f32;
                file[RATE as usize / 2 + i] = 0.3 * (std::f32::consts::TAU * 1_000.0 * t).sin();
            }
            file.extend(case.mic());
            wav(&case.file(), &file);
            wav(&format!("longe-{}", case.voices + 1), &case.far());
        }
    }

    /// O que saiu do navegador, a partir do fim do silêncio do arquivo.
    fn theirs(name: &str) -> Vec<f32> {
        let bytes = std::fs::read(dir().join(format!("{name}.f32"))).unwrap();
        let samples = bytes.as_chunks::<4>().0.iter();
        samples.map(|b| f32::from_le_bytes(*b)).collect()
    }

    /// Tira o atraso de `out` em relação a `near`.
    fn line_up(near: &[f32], out: &[f32]) -> Vec<f32> {
        let near = &near[..5 * RATE as usize];
        let score = |lag: usize, step: usize| {
            let pairs = near.iter().zip(&out[lag..]).step_by(step);
            pairs.map(|(a, b)| a * b).sum::<f32>()
        };
        let best = |lags: std::iter::StepBy<std::ops::Range<usize>>, step| {
            lags.max_by(|a, b| score(*a, step).total_cmp(&score(*b, step)))
                .unwrap()
        };
        let rough = best((0..9_600).step_by(8), 7);
        let lag = best((rough.saturating_sub(8)..rough + 9).step_by(1), 3);
        out[lag..].to_vec()
    }

    fn line(case: &Case, ours: bool) -> String {
        let out = match ours {
            true => case.ours(true),
            false => theirs(&case.file()),
        };
        let title = format!(
            "{:16} {:9}",
            case.file(),
            if ours { "nosso" } else { "navegador" }
        );
        if !case.talking {
            let end = SECONDS * RATE as usize - 9_600;
            let left = power(after(&out[..end], LEARN));
            let removed = db(power(after(&case.mic()[..end], LEARN)) / left);
            return format!("{title} tira {removed:5.1} dB, sobra {:.1} dB", db(left));
        }
        let alone = match ours {
            true => Case {
                name: "so-eu",
                room: None,
                ..*case
            }
            .ours(false),
            false => theirs(&format!("so-eu-{}", case.voices + 1)),
        };
        let near = case.near();
        let (alone, out) = (line_up(&near, &alone), line_up(&near, &out));
        let parts: String = (0..SECONDS / STEP - 1)
            .map(|n| {
                let part = n * STEP * RATE as usize..(n + 1) * STEP * RATE as usize;
                format!("{:4.0}", heard(&alone[part.clone()], &out[part]).1)
            })
            .collect();
        format!("{title} some, em % a cada {STEP} s: {parts}")
    }

    #[test]
    #[ignore = "é parte de testes/eco-comparado"]
    fn compara() {
        let cases = cases();
        // Cada um leva uns segundos: todos juntos cabem em um minuto.
        std::thread::scope(|scope| {
            let all: Vec<_> = cases
                .iter()
                .filter(|case| case.name != "so-eu")
                .flat_map(|case| [false, true].map(|ours| scope.spawn(move || line(case, ours))))
                .collect();
            for one in all {
                println!("{}", one.join().unwrap());
            }
        });
    }
}
