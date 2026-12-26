//! Rede e relógios de mentira: cada pacote tem hora marcada pra chegar.

use super::*;
use crate::{
    codec::{Codec, Packet},
    fake::FakeCodec,
};

const TONE: f32 = 440.0;

/// Um sorteio que sai sempre igual, de 0 a 1.
fn dice(n: u64) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1234_5678;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 40) as f32 / (1 << 24) as f32
}

struct Sent {
    /// Quando chega, em microssegundos no relógio de quem ouve.
    arrives: u64,
    seq: u32,
    time: u64,
    last: bool,
    data: Vec<u8>,
}

/// O que a rede faz com um pacote: `None` perde, ou quantos ms ele demora.
type Network<'a> = &'a dyn Fn(u64) -> Option<f32>;

struct Talk {
    kind: Kind,
    /// O relógio de quem fala anda isto mais rápido.
    faster: f64,
    /// A altura do som em cada pacote; `None` é mudo.
    level: fn(u64) -> Option<f32>,
}

const TALK: Talk = Talk {
    kind: Kind::Voice,
    faster: 0.0,
    level: |_| Some(0.3),
};

impl Talk {
    /// `count` pacotes de 20 ms, já na ordem em que chegam.
    fn send(&self, count: u64, network: Network) -> Vec<Sent> {
        let mut encoder = FakeCodec.encoder(self.kind).unwrap();
        let (channels, mut seq) = (self.kind.channels(), 0);
        let mut all = Vec::new();
        for n in 0..count {
            let Some(level) = (self.level)(n) else {
                continue;
            };
            let pcm: Vec<f32> = (0..PACKET * channels)
                .map(|i| {
                    let frame = n * PACKET as u64 + (i / channels) as u64;
                    let angle = frame as f64 * f64::from(TONE) / f64::from(RATE);
                    level * (angle.fract() as f32 * std::f32::consts::TAU).sin()
                })
                .collect();
            let mut data = vec![0; MAX_PACKET];
            let size = encoder.encode(&pcm, &mut data).unwrap();
            data.truncate(size);
            // A hora de quem fala não tem nada a ver com a de quem ouve.
            let time = 77_000_000 + n * 20_000;
            let real = 9_000_000.0 + n as f64 * 20_000.0 / (1.0 + self.faster);
            if let Some(delay) = network(n) {
                all.push(Sent {
                    arrives: (real + f64::from(delay) * 1_000.0) as u64,
                    seq,
                    time,
                    last: (self.level)(n + 1).is_none(),
                    data,
                });
            }
            seq += 1;
        }
        all.sort_by_key(|p| p.arrives);
        all
    }
}

struct Heard {
    out: Vec<f32>,
    stats: Stats,
    /// O atraso da fila a cada 10 ms.
    delays: Vec<u32>,
}

impl Heard {
    /// O maior salto entre duas amostras: um estalo aparece aqui.
    fn click(&self) -> f32 {
        let pairs = self.out.windows(2);
        pairs.map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
    }

    fn part(&self, from: f32, to: f32) -> &[f32] {
        let at = |s: f32| (s * RATE as f32) as usize;
        &self.out[at(from)..at(to).min(self.out.len())]
    }

    /// Que parte do tempo ficou sem som.
    fn silence(&self, from: f32, to: f32) -> f32 {
        let blocks: Vec<bool> = self
            .part(from, to)
            .chunks(BLOCK)
            .map(|b| power(b) < 1e-4)
            .collect();
        blocks.iter().filter(|quiet| **quiet).count() as f32 / blocks.len() as f32
    }
}

/// O maior salto natural do tom, com folga pro arredondamento e pras emendas.
const SMOOTH: f32 = 0.3 * std::f32::consts::TAU * TONE / RATE as f32 + 0.012;

fn listen(kind: Kind, packets: &[Sent], seconds: f32) -> Heard {
    let mut queue = Queue::new(kind, FakeCodec.decoder(kind).unwrap());
    hear(&mut queue, packets, 9_000_000, seconds)
}

fn hear(queue: &mut Queue, packets: &[Sent], start: u64, seconds: f32) -> Heard {
    let channels = queue.channels;
    let (mut out, mut delays) = (Vec::new(), Vec::new());
    let mut coming = packets.iter().peekable();
    for block in 0..(seconds * 100.0) as u64 {
        let now = start + block * 10_000;
        while let Some(p) = coming.next_if(|p| p.arrives <= now) {
            let packet = Packet {
                seq: p.seq,
                time: p.time,
                last: p.last,
                data: &p.data,
            };
            queue.push(Parcel::new(p.arrives, &packet).unwrap());
        }
        let mut part = vec![0.0; BLOCK * channels];
        queue.pull(now, &mut part);
        out.extend(part.chunks_exact(channels).map(|f| f[0]));
        delays.push(queue.stats().delay);
    }
    Heard {
        out,
        stats: queue.stats(),
        delays,
    }
}

#[test]
fn rede_boa_nao_mexe_no_som_e_espera_pouco() {
    for kind in [Kind::Voice, Kind::Screen] {
        let packets = Talk { kind, ..TALK }.send(500, &|_| Some(30.0));
        let heard = listen(kind, &packets, 9.9);
        let Stats {
            hidden,
            late,
            skipped,
            damaged,
            ..
        } = heard.stats;
        assert_eq!((hidden, late, skipped, damaged), (0, 0, 0, 0));
        assert!(heard.stats.delay <= 70, "{:?}", heard.stats);
        assert_eq!(heard.silence(0.2, 9.9), 0.0);
        // Em estéreo, a compressão falsa manda metade das amostras: o degrau dobra.
        let smooth = SMOOTH * if kind == Kind::Screen { 1.5 } else { 1.0 };
        assert!(heard.click() < smooth, "{}", heard.click());
    }
}

#[test]
fn perda_solta_e_escondida_uma_por_uma() {
    let lost = |n: u64| dice(n) < 0.1;
    let packets = TALK.send(1_000, &|n| (!lost(n)).then_some(30.0));
    let heard = listen(Kind::Voice, &packets, 19.9);
    let real = (0..990).filter(|n| lost(*n)).count() as u32;
    assert!(real > 80);
    assert!(heard.stats.hidden.abs_diff(real) <= 3, "{:?}", heard.stats);
    assert_eq!((heard.stats.late, heard.stats.skipped), (0, 0));
    // Perder não é atrasar: a espera não cresce.
    assert!(heard.stats.delay <= 60, "{:?}", heard.stats);
    assert!(heard.silence(0.2, 19.9) < 0.005);
    assert!(heard.click() < SMOOTH * 1.5, "{}", heard.click());
}

#[test]
fn fora_de_ordem_e_repetido_nao_se_ouve() {
    // Um a cada cinco demora 25 ms a mais, e o seguinte passa na frente dele.
    let mut packets = TALK.send(500, &|n| Some(if n % 5 == 0 { 55.0 } else { 30.0 }));
    let copies: Vec<Sent> = packets
        .iter()
        .step_by(3)
        .map(|p| Sent {
            arrives: p.arrives + 3_000,
            data: p.data.clone(),
            ..*p
        })
        .collect();
    packets.extend(copies);
    packets.sort_by_key(|p| p.arrives);
    let heard = listen(Kind::Voice, &packets, 9.9);
    assert!(heard.stats.hidden <= 1, "{:?}", heard.stats);
    assert_eq!(heard.stats.skipped, 0);
    assert!(heard.click() < SMOOTH, "{}", heard.click());
}

#[test]
fn a_espera_cresce_quando_a_rede_piora_e_encolhe_quando_melhora() {
    // 20 s de rede boa, 20 s tremendo até 120 ms, 60 s boa.
    let packets = TALK.send(5_000, &|n| {
        let shaking = (1_000..2_000).contains(&n);
        Some(30.0 + if shaking { dice(n) * 120.0 } else { 0.0 })
    });
    let heard = listen(Kind::Voice, &packets, 99.0);
    let average = |from: usize, to: usize| {
        let part = &heard.delays[from * 100..to * 100];
        part.iter().sum::<u32>() / part.len() as u32
    };
    let (before, during, after) = (average(10, 20), average(30, 40), average(85, 95));
    assert!(before < 60, "{before}");
    assert!((100..180).contains(&during), "{during}");
    assert!(after < 60, "{after}");
    // Depois de se acostumar, quase nada falta.
    assert!(heard.silence(25.0, 99.0) < 0.01);
    assert!(heard.stats.hidden < 40, "{:?}", heard.stats);
}

#[test]
fn numa_pausa_da_fala_a_espera_encolhe_bem_mais_rapido() {
    let quiet = Talk {
        // Fala 0,6 s e respira 0,4 s, sem parar de mandar.
        level: |n| Some(if n % 50 < 30 { 0.3 } else { 0.0005 }),
        ..TALK
    };
    let network = |n: u64| Some(30.0 + if n < 500 { dice(n) * 200.0 } else { 0.0 });
    // O som de uma tela não é encurtado no meio, só nas pausas.
    let settle = |talk: Talk| {
        let talk = Talk {
            kind: Kind::Screen,
            ..talk
        };
        let heard = listen(Kind::Screen, &talk.send(6_000, &network), 119.0);
        (1_000..11_900).find(|i| heard.delays[*i] < 80).unwrap()
    };
    let (with_pauses, without) = (settle(quiet), settle(TALK));
    assert!(with_pauses * 3 / 2 < without, "{with_pauses} {without}");
}

#[test]
fn encurtar_a_voz_nao_muda_o_tom() {
    let network = |n: u64| Some(30.0 + if n < 100 { dice(n) * 250.0 } else { 0.0 });
    let heard = listen(Kind::Voice, &TALK.send(2_000, &network), 39.0);
    let shrinking = (200..3_900).find(|i| heard.delays[*i] < 80).unwrap();
    // Passagens por zero num trecho que inclui a encolhida.
    let end = shrinking as f32 / 100.0;
    let part = heard.part(end - 2.0, end);
    let turns = part
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    assert!((turns as f32 / 2.0 - TONE).abs() < 6.0, "{turns}");
    assert!(heard.click() < SMOOTH * 2.0, "{}", heard.click());
}

#[test]
fn rajada_travada_meio_segundo_volta_sem_ficar_atrasada() {
    // De 5,0 s a 5,5 s nada passa; depois chega tudo de uma vez.
    let packets = TALK.send(1_500, &|n| {
        let sent = n as f32 * 20.0;
        Some(if (5_000.0..5_500.0).contains(&sent) {
            5_530.0 - sent
        } else {
            30.0
        })
    });
    let heard = listen(Kind::Voice, &packets, 29.9);
    // A voz volta logo, espera mais por uns segundos e depois encolhe de novo.
    assert_eq!(heard.silence(5.8, 29.9), 0.0);
    assert!(heard.delays[620] <= 310, "{}", heard.delays[620]);
    assert!(heard.delays[2_000] <= 80, "{}", heard.delays[2_000]);
    assert!(heard.stats.skipped > 0);
    // No buraco, some aos poucos e sem estalo.
    assert!(heard.stats.hidden <= MAX_HIDDEN);
    assert!(heard.click() < SMOOTH * 2.0, "{}", heard.click());
}

#[test]
fn perda_seguida_curta_e_disfarcada_e_a_longa_cala() {
    // 80 ms sumidos em 3 s, e 1 s inteiro sumido em 6 s.
    let packets = TALK.send(500, &|n| {
        (!(150..154).contains(&n) && !(300..350).contains(&n)).then_some(30.0)
    });
    let heard = listen(Kind::Voice, &packets, 9.9);
    assert!(heard.silence(2.9, 3.3) < 0.1);
    assert!(heard.silence(6.3, 6.9) > 0.99);
    assert_eq!(heard.silence(7.3, 9.9), 0.0);
    assert_eq!(heard.stats.hidden, 4 + MAX_HIDDEN);
    assert!(heard.stats.delay <= 80, "{:?}", heard.stats);
}

#[test]
fn mudo_longo_cala_na_hora_e_volta_sem_perder_o_comeco() {
    let talk = Talk {
        level: |n| (!(200..3_200).contains(&n)).then_some(0.3),
        faster: 0.0001,
        ..TALK
    };
    let heard = listen(Kind::Voice, &talk.send(3_500, &|_| Some(30.0)), 69.5);
    assert_eq!(heard.stats.hidden, 0, "pausa não é perda");
    assert_eq!(heard.silence(4.3, 63.9), 1.0);
    assert_eq!(heard.silence(64.3, 69.4), 0.0);
    // Tudo que foi falado depois da pausa tocou: 300 pacotes, menos o que ainda espera.
    let after = heard.part(63.9, 69.5);
    let first = after.iter().position(|s| s.abs() > 0.01).unwrap();
    assert!(first < RATE as usize * 3 / 10, "{first}");
    assert_eq!((heard.stats.late, heard.stats.skipped), (0, 0));
}

#[test]
fn sem_o_aviso_de_pausa_o_mudo_so_deixa_um_rabo_curto() {
    let talk = Talk {
        level: |n| (!(200..1_000).contains(&n)).then_some(0.3),
        ..TALK
    };
    let mut packets = talk.send(1_500, &|_| Some(30.0));
    packets.iter_mut().for_each(|p| p.last = false);
    let heard = listen(Kind::Voice, &packets, 29.5);
    assert_eq!(heard.stats.hidden, MAX_HIDDEN);
    assert_eq!(heard.silence(4.3, 19.9), 1.0);
    assert_eq!(heard.silence(20.3, 29.5), 0.0);
    assert_eq!((heard.stats.late, heard.stats.skipped), (0, 0));
}

#[test]
fn relogios_diferentes_nao_enchem_nem_esvaziam_a_fila() {
    // 200 partes por milhão é mais que placas de som de verdade costumam ter.
    for faster in [0.0002, -0.0002] {
        let talk = Talk { faster, ..TALK };
        let packets = talk.send(30_000, &|n| Some(30.0 + dice(n) * 8.0));
        let heard = listen(Kind::Voice, &packets, 598.0);
        assert!(heard.stats.hidden <= 2, "{:?}", heard.stats);
        assert_eq!((heard.stats.late, heard.stats.skipped), (0, 0));
        let late = &heard.delays[1_000..];
        let (least, most) = (late.iter().min().unwrap(), late.iter().max().unwrap());
        assert!(*least >= 15 && *most <= 75, "{least} a {most} ms");
        assert!(heard.click() < SMOOTH, "{}", heard.click());
        assert_eq!(heard.silence(0.3, 598.0), 0.0);
    }
}

#[test]
fn quem_fechou_e_abriu_o_app_volta_a_ser_ouvido() {
    let mut queue = Queue::new(Kind::Voice, FakeCodec.decoder(Kind::Voice).unwrap());
    let first = TALK.send(500, &|_| Some(30.0));
    hear(&mut queue, &first, 9_000_000, 10.0);
    // A numeração e a hora voltam ao começo, 10 s depois.
    for (restart, back) in [(10, 77_000_000), (20, 200_000)] {
        let mut again = TALK.send(500, &|_| Some(30.0));
        for p in &mut again {
            p.arrives += restart * 1_000_000;
            p.time -= back;
        }
        let heard = hear(&mut queue, &again, 9_000_000 + restart * 1_000_000, 10.0);
        assert_eq!(heard.silence(0.5, 9.9), 0.0, "volta de {back}");
        assert!(heard.stats.delay <= 80, "{:?}", heard.stats);
    }
}

#[test]
fn pacote_absurdo_nao_derruba_nem_cala() {
    let mut packets = TALK.send(500, &|_| Some(30.0));
    let crazy = [
        0,
        1,
        77_000_001,
        u64::MAX,
        u64::MAX - 1,
        1 << 63,
        78_000_000_000,
    ];
    for (i, time) in crazy.into_iter().enumerate() {
        let arrives = 10_000_000 + i as u64 * 700_000;
        for (data, more) in [(vec![7; i * MAX_PACKET / 6], 0), (vec![], 1)] {
            packets.push(Sent {
                arrives,
                seq: u32::MAX - i as u32,
                time: time.wrapping_add(more),
                last: i % 2 == 0,
                data,
            });
        }
    }
    packets.sort_by_key(|p| p.arrives);
    let heard = listen(Kind::Voice, &packets, 9.9);
    assert!(heard.out.iter().all(|s| s.is_finite() && s.abs() < 2.0));
    // Cada hora impossível custa um pedaço, mas a voz volta.
    assert_eq!(heard.silence(6.0, 9.9), 0.0);
    assert!(heard.stats.damaged > 0);

    let big = Packet {
        seq: 0,
        time: 0,
        last: false,
        data: &[0; MAX_PACKET + 1],
    };
    assert!(Parcel::new(0, &big).is_none());
}
