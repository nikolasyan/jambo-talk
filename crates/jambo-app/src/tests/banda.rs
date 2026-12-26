//! Quanto mandar, com a conta de banda de verdade do `jambo-core` (`meter.rs`) numa internet
//! simulada: o que sai entra numa fila, e a conta e o orçamento só sabem o que ela mostra.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use meter::{Bandwidth, Heard};

use crate::{
    budget::{Ask, Asks, Budget, CutReason, Plan},
    problems::ProblemId,
    settings::Quality,
    *,
};

#[allow(dead_code)]
#[path = "../../../jambo-core/src/media/meter.rs"]
mod meter;

const MBPS: f64 = 1e6;
const VOICE: f64 = 50e3;

fn cam(quality: Quality) -> Ask {
    Ask {
        cam: Some(quality.cam().into()),
        ..Ask::default()
    }
}

fn screen(quality: Quality) -> Ask {
    Ask {
        screen: Some(quality.screen().into()),
        screen_sound: true,
        ..Ask::default()
    }
}

fn both() -> Ask {
    Ask {
        cam: cam(Quality::Alta).cam,
        ..screen(Quality::Media)
    }
}

/// O caminho até uma pessoa. A subida deste PC é de todas; a descida é só dela.
struct Path {
    band: Bandwidth,
    ask: Ask,
    down: f64,
    queue: f64,
    bytes: u64,
    /// Vídeo esperando a vez neste PC: o `jambo-core` solta no ritmo da banda medida.
    waiting: f64,
    /// Sem vídeo passando, o `jambo-core` não mede a banda.
    video: bool,
    /// Quanto da taxa a imagem usa, de 0 a 1. Uma tela parada usa quase nada.
    busy: f64,
}

struct Sim {
    now: Instant,
    start: Instant,
    up: f64,
    up_queue: f64,
    paths: Vec<Path>,
    budget: Budget,
    asks: Asks,
    plans: BTreeMap<PeerId, Plan>,
    /// O `jambo-core` segura o vídeo no ritmo da banda. Sem isso, a fila é só culpa daqui.
    paced: bool,
    /// Quanto tempo, em ms, a voz esperou mais de 100 ms: no total e o maior trecho seguido.
    slow: (u32, u32),
    streak: u32,
    worst: f64,
    /// Quantas vezes uma compressão mudou de taxa.
    changes: u32,
}

impl Sim {
    fn new(people: usize, ask: Ask, up: f64, paced: bool) -> Self {
        let now = Instant::now();
        let path = |_| Path {
            band: Bandwidth::new(now),
            ask,
            down: 1000.0 * MBPS,
            queue: 0.0,
            bytes: 0,
            waiting: 0.0,
            video: false,
            busy: 1.0,
        };
        Self {
            now,
            start: now,
            up,
            up_queue: 0.0,
            paths: (0..people).map(path).collect(),
            budget: Budget::default(),
            asks: Asks::new(),
            plans: BTreeMap::new(),
            paced,
            slow: (0, 0),
            streak: 0,
            worst: 0.0,
            changes: 0,
        }
    }

    /// Um segundo: o orçamento decide, e a internet leva o que ele mandou.
    fn second(&mut self) {
        let at = self.now - self.start + Duration::from_secs(100);
        let measured = self.now > self.start;
        for (i, path) in self.paths.iter().enumerate() {
            let queue = ((self.up_queue / self.up + path.queue / path.down) * 1000.0) as f32;
            let m = Measure {
                up_bps: path.band.measured(),
                up_floor: path.band.is_floor(self.now),
                rtt_ms: Some(40.0 + queue),
                queue_ms: measured.then_some(queue),
                loss: Some(0.0),
                ..Measure::default()
            };
            self.asks.insert(format!("p{i}"), (path.ask, m, Some(at)));
        }
        let before = self.rates();
        self.plans = self.budget.plan(&self.asks, at);
        let after = self.rates();
        let same = before.iter().zip(&after).filter(|(b, a)| b == a).count();
        self.changes += (before.len() - same) as u32;
        let sent: Vec<(f64, f64)> = (0..self.paths.len()).map(|i| self.sent(i)).collect();
        for _ in 0..10 {
            self.tenth(&sent);
        }
    }

    fn tenth(&mut self, sent: &[(f64, f64)]) {
        self.now += Duration::from_millis(100);
        let mut out = Vec::new();
        for (path, (sound, video)) in self.paths.iter_mut().zip(sent) {
            path.video = *video > 0.0;
            path.waiting += video * path.busy * 0.1;
            let most = path.band.bps() as f64;
            let go = if self.paced {
                path.waiting.min(path.band.pace() as f64 * 0.1)
            } else {
                path.waiting
            };
            path.waiting -= go;
            if path.waiting > most {
                // Mais de 1 s de atraso: o `jambo-core` larga o que esperava.
                path.waiting = 0.0;
                path.band.late(self.now, Duration::from_millis(40));
            }
            out.push(sound * 0.1 + go);
        }
        let all: f64 = self.up_queue + out.iter().sum::<f64>();
        let share = (self.up * 0.1 / all).min(1.0);
        let total: f64 = out.iter().sum();
        let left = all * share;
        self.up_queue = all - left;
        let at_us = (self.now - self.start).as_micros() as u64;
        let mut worst: f64 = 0.0;
        let shared = self.paths.iter().filter(|path| path.video).count() > 1;
        for (path, out) in self.paths.iter_mut().zip(out) {
            path.queue += left * out / total;
            let arrived = path.queue.min(path.down * 0.1);
            path.queue -= arrived;
            path.bytes += (arrived / 8.0) as u64;
            let queue = self.up_queue / self.up + path.queue / path.down;
            worst = worst.max(queue);
            let queue = Duration::from_secs_f64(queue);
            let rtt = Duration::from_millis(40) + queue;
            let (bytes, loss) = (path.bytes, 0.0);
            let heard = Heard {
                at_us,
                bytes,
                queue,
                loss,
                rtt,
            };
            path.band.share(shared);
            if path.video {
                path.band.hear(self.now, heard);
            } else {
                path.band.rest();
            }
        }
        self.worst = self.worst.max(worst);
        self.streak = if worst > 0.1 { self.streak + 100 } else { 0 };
        self.slow.0 += if worst > 0.1 { 100 } else { 0 };
        self.slow.1 = self.slow.1.max(self.streak);
    }

    /// O som e o vídeo que vão pra essa pessoa, em bits por segundo.
    fn sent(&self, i: usize) -> (f64, f64) {
        let sends = self.plans[&format!("p{i}")].sends;
        let ask = self.paths[i].ask;
        let video = |kind, good: Option<Encoding>, level| {
            let Some(good) = good else { return 0.0 };
            let (good, light) = self.budget.encodings(kind, good);
            let rate = |e: Option<Encoding>| f64::from(e.expect("sem compressão ligada").bitrate);
            match level {
                Level::Off => 0.0,
                Level::Light => rate(light),
                Level::Good => rate(good),
            }
        };
        let sound = if sends.screen_sound { 140e3 } else { 0.0 };
        let videos =
            video(Video::Cam, ask.cam, sends.cam) + video(Video::Screen, ask.screen, sends.screen);
        (VOICE + sound, videos)
    }

    fn rates(&self) -> Vec<Option<u32>> {
        let ask = self.paths[0].ask;
        [(Video::Cam, ask.cam), (Video::Screen, ask.screen)]
            .into_iter()
            .filter_map(|(kind, good)| Some(self.budget.encodings(kind, good?)))
            .flat_map(|(good, light)| [good.map(|e| e.bitrate), light.map(|e| e.bitrate)])
            .collect()
    }

    /// Essa pessoa recebe tudo na qualidade escolhida.
    fn is_full(&self, i: usize) -> bool {
        let ask = self.paths[i].ask;
        let full = [ask.cam, ask.screen].into_iter().flatten();
        let full: f64 = full.map(|e| f64::from(e.bitrate)).sum();
        self.sent(i).1 >= full
    }

    fn all_full(&self) -> bool {
        (0..self.paths.len()).all(|i| self.is_full(i))
    }

    fn run(&mut self, secs: u32) {
        for _ in 0..secs {
            self.second();
        }
    }

    /// Em quantos segundos todos recebem tudo.
    fn until_full(&mut self, most: u32) -> Option<u32> {
        (1..=most).find(|_| {
            self.second();
            self.all_full()
        })
    }
}

#[test]
fn com_internet_boa_todos_recebem_tudo_em_ate_20_segundos() {
    for ask in [cam(Quality::Alta), screen(Quality::Media), both()] {
        for people in 1..=3 {
            for paced in [true, false] {
                let mut sim = Sim::new(people, ask, 20.0 * MBPS, paced);
                let secs = sim.until_full(20);
                assert!(secs.is_some(), "{people} pessoas, {ask:?}");
                sim.run(300);
                assert!(sim.all_full(), "tem que ficar");
                assert_eq!(sim.slow, (0, 0));
            }
        }
    }
}

/// O tempo conta de quando a imagem aparece.
#[test]
fn a_tela_fica_boa_em_5_segundos_e_inteira_em_10() {
    for quality in [Quality::Media, Quality::Alta, Quality::Fluida] {
        for people in [1, 2, 3, 5] {
            let mut sim = Sim::new(people, screen(quality), 50.0 * MBPS, true);
            let every = |sim: &Sim, level: fn(Level) -> bool| {
                sim.plans.values().all(|plan| level(plan.sends.screen))
            };
            let until = |sim: &mut Sim, done: &dyn Fn(&Sim) -> bool| {
                (1..=30).find(|_| {
                    sim.second();
                    done(sim)
                })
            };
            until(&mut sim, &|sim| every(sim, |level| level != Level::Off)).unwrap();
            let good = until(&mut sim, &|sim| every(sim, |level| level == Level::Good)).unwrap();
            let full = until(&mut sim, &Sim::all_full).unwrap() + good;
            assert!(good <= 5 && full <= 10, "{people}: {good} s e {full} s");
            assert_eq!(sim.slow, (0, 0));
        }
    }
}

/// Mais alguém abre a tela: quem já via segue na boa e perde pouco, por pouco tempo.
#[test]
fn quem_chega_nao_derruba_a_imagem_de_quem_ja_via() {
    for quality in [Quality::Media, Quality::Alta, Quality::Fluida] {
        for before in 1..=4 {
            let ask = screen(quality);
            let mut sim = Sim::new(before + 1, ask, 50.0 * MBPS, true);
            sim.paths[before].ask = Ask::default();
            sim.run(60);
            let full = sim.sent(0).1;
            sim.paths[before].ask = ask;
            let (mut least, mut less) = (full, 0);
            for _ in 0..30 {
                sim.second();
                assert_eq!(sim.plans["p0"].sends.screen, Level::Good);
                least = least.min(sim.sent(0).1);
                less += u32::from(sim.sent(0).1 < full);
            }
            assert!(sim.all_full(), "{before} e mais um, {quality:?}");
            assert!(
                least >= full * 0.5 && less <= 3,
                "{before} e mais um, {quality:?}: de {full} pra {least}, {less} s"
            );
        }
    }
}

/// O mesmo numa internet que não leva a tela pra mais um: a voz não pode pagar.
#[test]
fn quem_chega_numa_internet_curta_nao_segura_a_voz() {
    for mbps in [1.0, 2.0, 3.0, 5.0, 8.0] {
        for (weak, down) in [(false, 1000.0), (true, 1.5)] {
            let mut sim = Sim::new(3, screen(Quality::Alta), mbps * MBPS, true);
            sim.paths[2].ask = Ask::default();
            sim.paths[2].down = down * MBPS;
            sim.run(60);
            sim.paths[2].ask = sim.paths[0].ask;
            sim.run(300);
            assert!(sim.slow.1 <= 300, "{mbps} Mbps, {weak}: {:?}", sim.slow);
            assert!(sim.slow.0 <= 1500, "{mbps} Mbps, {weak}: {:?}", sim.slow);
        }
    }
}

#[test]
fn depois_de_um_engasgo_de_5_segundos_volta_em_ate_30() {
    for ask in [cam(Quality::Alta), screen(Quality::Media), both()] {
        for people in 1..=3 {
            for (paced, before) in [(true, 60), (true, 600), (false, 60)] {
                let mut sim = Sim::new(people, ask, 20.0 * MBPS, paced);
                sim.run(before);
                sim.up = 0.5 * MBPS;
                sim.run(5);
                assert!(!sim.all_full());
                sim.up = 20.0 * MBPS;
                let secs = sim.until_full(30);
                assert!(secs.is_some(), "{people} pessoas, {ask:?}, {paced}");
            }
        }
    }
}

#[test]
fn internet_fraca_nao_segura_a_voz() {
    let slow = |people, ask, mbps, paced| {
        let mut sim = Sim::new(people, ask, mbps * MBPS, paced);
        // O começo sobe rápido e passa do que cabe uma vez. O ritmo do `jambo-core` segura; sem
        // ele, a voz espera, mas pouco e só ali.
        sim.run(60);
        assert!(sim.slow.0 <= 3000, "{mbps} Mbps: {:?}", sim.slow);
        if !paced {
            sim.slow = (0, 0);
        }
        sim.run(1740);
        if paced && people == 1 {
            assert_eq!(sim.slow, (0, 0), "{mbps} Mbps: a voz não espera nada");
        }
        let any = sim.plans.values().any(|p| p.sends != Sends::default());
        assert!(any, "alguma imagem cabe em {mbps} Mbps");
        assert!(sim.slow.1 <= 600, "{mbps} Mbps: {:?}", sim.slow);
        assert!(sim.slow.0 <= 6000, "{mbps} Mbps: {:?}", sim.slow);
        // Com câmera e tela na leve, as duas mudam juntas.
        let videos = u32::from(ask.cam.is_some()) + u32::from(ask.screen.is_some());
        let each = sim.changes / videos;
        assert!(each <= 95, "{each} trocas de cada imagem em meia hora");
    };
    for paced in [true, false] {
        for ask in [cam(Quality::Alta), screen(Quality::Media), both()] {
            for mbps in [0.6, 0.8, 1.0, 1.3, 1.6, 2.0, 3.0] {
                slow(1, ask, mbps, paced);
            }
        }
    }
    // Quatro câmeras na mesma subida de 1 Mbps.
    slow(4, cam(Quality::Alta), 1.0, true);
}

#[test]
fn comeca_so_com_voz_e_sobe_um_degrau_por_vez() {
    let mut sim = Sim::new(1, screen(Quality::Media), 20.0 * MBPS, true);
    let mut seen = Vec::new();
    let mut first = None;
    for sec in 0..30 {
        sim.second();
        let (sound, video) = sim.sent(0);
        let level = sim.plans["p0"].sends.screen;
        assert_eq!(sim.plans["p0"].cut, None, "só começando: não é problema");
        if video > 0.0 && first.is_none() {
            first = Some((sec, level, video));
        }
        if let Some(before) = seen.last() {
            let more = (sound + video) / *before;
            assert!(*before == VOICE || more <= 1.55, "{more}");
        }
        seen.push(sound + video);
    }
    // A primeira volta não tem medida. Depois, 1,5 s de voz boa.
    let (sec, level, video) = first.unwrap();
    assert_eq!((sec, level), (3, Level::Light));
    assert_eq!(video, 150e3, "a taxa mais baixa");
}

/// No `jambo-core`, a banda só é medida com vídeo passando, e a fila também com a voz. Se a
/// primeira imagem esperasse a banda, nunca sairia.
#[test]
fn a_primeira_imagem_nao_espera_a_banda() {
    let mut budget = Budget::default();
    let mut screen = Level::Off;
    for sec in 0..10 {
        let at = Duration::from_secs(sec);
        let m = Measure {
            queue_ms: Some(3.0),
            ..Measure::default()
        };
        let asks = Asks::from([("ana".into(), (both(), m, Some(at)))]);
        screen = budget.plan(&asks, at)["ana"].sends.screen;
        assert_eq!(screen != Level::Off, sec >= 2);
    }
    assert_eq!(screen, Level::Light, "sem a banda, não sobe daí");
}

#[test]
fn sem_medida_nada_de_imagem() {
    let mut budget = Budget::default();
    for sec in 0..60 {
        let at = Duration::from_secs(sec);
        let m = Measure::default();
        let asks = Asks::from([("ana".into(), (both(), m, Some(at)))]);
        assert_eq!(budget.plan(&asks, at)["ana"].sends, Sends::default());
    }
}

#[test]
fn internet_fraca_de_um_so_nao_piora_a_dos_outros() {
    let mut sim = Sim::new(3, both(), 100.0 * MBPS, true);
    sim.paths[0].down = 1.5 * MBPS;
    sim.run(120);
    let mut worse = 0;
    for _ in 0..1800 {
        sim.second();
        worse += u32::from(!(sim.is_full(1) && sim.is_full(2)));
    }
    assert!(!sim.is_full(0) && sim.plans["p0"].sends.screen != Level::Off);
    assert_eq!(sim.plans["p0"].cut, Some(CutReason::Internet));
    assert_eq!(worse, 0, "segundos em que os outros perderam qualidade");
}

#[test]
fn quem_chega_depois_alcanca_os_outros() {
    let mut sim = Sim::new(2, screen(Quality::Media), 20.0 * MBPS, true);
    sim.paths[1].ask = Ask::default();
    sim.run(60);
    assert!(sim.is_full(0));
    sim.paths[1].ask = sim.paths[0].ask;
    assert!(sim.until_full(30).is_some());
}

#[test]
fn quem_ja_falhou_volta_pra_boa_quando_a_internet_dele_melhora() {
    let mut sim = Sim::new(2, cam(Quality::Alta), 20.0 * MBPS, true);
    sim.paths[0].down = 0.7 * MBPS;
    sim.run(120);
    assert!(!sim.is_full(0) && sim.is_full(1));
    sim.paths[0].down = 20.0 * MBPS;
    assert!(sim.until_full(300).is_some());
}

#[test]
fn pelo_intermediario_so_a_leve_e_com_o_motivo() {
    let mut sim = Sim::new(2, both(), 50.0 * MBPS, true);
    sim.paths[0].ask.relayed = true;
    sim.run(120);
    let light = Sends {
        cam: Level::Light,
        screen: Level::Light,
        screen_sound: true,
    };
    let expected = Plan {
        sends: light,
        cut: Some(CutReason::Relay),
        ..Plan::default()
    };
    assert_eq!(sim.plans["p0"], expected);
    assert!(sim.is_full(1));
    // Conseguiu a ligação direta: sobe. E voltou pro intermediário: desce na hora.
    sim.paths[0].ask.relayed = false;
    assert!(sim.until_full(60).is_some());
    sim.paths[0].ask.relayed = true;
    sim.second();
    assert_eq!(sim.plans["p0"].sends, light);
}

#[test]
fn perda_corta_mesmo_sem_fila() {
    let mut budget = Budget::default();
    let mut last = Plan::default();
    for sec in 0..60 {
        let at = Duration::from_secs(sec);
        let m = Measure {
            up_bps: Some(50_000_000),
            queue_ms: Some(0.0),
            loss: Some(if sec < 30 { 0.0 } else { 0.2 }),
            ..Measure::default()
        };
        let asks = Asks::from([("ana".into(), (cam(Quality::Alta), m, Some(at)))]);
        last = budget.plan(&asks, at)["ana"];
        if sec == 29 {
            assert_eq!(last.sends.cam, Level::Good);
        }
    }
    let expected = Plan {
        cut: Some(CutReason::Internet),
        stopped: true,
        visible: true,
        ..Plan::default()
    };
    assert_eq!(last, expected);
}

#[test]
fn repetir_a_conta_sem_medida_nova_nao_muda_nada() {
    let mut sim = Sim::new(1, both(), 20.0 * MBPS, true);
    sim.run(10);
    let before = (sim.plans.clone(), sim.rates());
    let now = Duration::from_secs(900);
    for _ in 0..100 {
        sim.plans = sim.budget.plan(&sim.asks, now);
    }
    assert_eq!((sim.plans.clone(), sim.rates()), before);
}

#[test]
fn a_leve_nunca_passa_da_boa_e_o_corte_segue_a_ordem_do_combinado() {
    for quality in Quality::ALL {
        for (kind, preset) in [
            (Video::Cam, quality.cam()),
            (Video::Screen, quality.screen()),
        ] {
            let good = Encoding::from(preset);
            let light = crate::budget::light_of(kind, good);
            assert!(light.bitrate <= good.bitrate && light.height <= good.height);
            assert!(light.height <= 480 && light.width <= good.width);
        }
    }
    use Level::{Good, Light, Off};
    let order: Vec<_> = (0..=4).map(|cut| both().sends(cut)).collect();
    let order: Vec<_> = order.iter().map(|s| (s.screen, s.cam)).collect();
    let expected = [
        (Good, Good),
        (Light, Good),
        (Light, Light),
        (Light, Off),
        (Off, Off),
    ];
    assert_eq!(order, expected);
}

#[test]
fn escolha_que_ja_e_leve_usa_uma_compressao_so() {
    let mut sim = Sim::new(2, cam(Quality::Leve), 20.0 * MBPS, true);
    sim.paths[0].ask.relayed = true;
    assert!(sim.until_full(30).is_some());
    let good = sim.paths[0].ask.cam.unwrap();
    assert_eq!(sim.budget.encodings(Video::Cam, good), (Some(good), None));
}

/// Uma internet que leva isto folgado, sem fila nem perda, por 10 minutos.
#[test]
fn a_camera_chega_com_a_tela_ligada_e_internet_curta() {
    for (sound, up) in [
        (false, 600_000),
        (false, 700_000),
        (true, 700_000),
        (true, 780_000),
        (true, 900_000),
    ] {
        let ask = Ask {
            screen_sound: sound,
            ..both()
        };
        let mut budget = Budget::default();
        let mut without = 0;
        for sec in 1..600 {
            let at = Duration::from_secs(sec);
            let m = Measure {
                queue_ms: Some(5.0),
                up_bps: Some(up),
                loss: Some(0.0),
                ..Measure::default()
            };
            let asks = Asks::from([("ana".into(), (ask, m, Some(at)))]);
            let sends = budget.plan(&asks, at)["ana"].sends;
            without += u32::from(sends.cam == Level::Off || sends.screen == Level::Off);
        }
        assert!(without <= 5, "{sound} {up}: {without} s sem as duas");
    }
}

/// Liga a segunda imagem em vários momentos da subida da primeira. Devolve o pior tempo até a
/// segunda aparecer, e por quantos segundos a primeira sumiu. Se a internet acabou de engasgar,
/// a voz tem que voltar ao normal antes: 1 s a mais.
fn second_image(first: Ask, mbps: f64) -> (u32, u32) {
    let is_on = |ask: Ask, sends: Sends| {
        (ask.cam.is_none() || sends.cam != Level::Off)
            && (ask.screen.is_none() || sends.screen != Level::Off)
    };
    let (mut wait, mut lost) = (0, 0);
    for before in 4..90 {
        let mut sim = Sim::new(1, first, mbps * MBPS, true);
        sim.run(before - 2);
        sim.worst = 0.0;
        sim.run(2);
        let choked = u32::from(sim.worst > 0.04);
        sim.paths[0].ask = both();
        let mut came = None;
        for sec in 1..=60 {
            sim.second();
            let sends = sim.plans["p0"].sends;
            if is_on(both(), sends) {
                came.get_or_insert(sec);
            }
            lost += u32::from(!is_on(first, sends));
        }
        wait = wait.max(came.unwrap_or(999) - choked);
    }
    (wait, lost)
}

#[test]
fn ligar_a_camera_com_a_tela_no_ar_leva_ate_2_segundos() {
    for mbps in [0.6, 0.7, 0.78, 0.9, 1.3, 3.0, 20.0] {
        let (wait, lost) = second_image(screen(Quality::Media), mbps);
        assert!(wait <= 2 && lost == 0, "{mbps} Mbps: {wait} s, {lost} s");
    }
}

#[test]
fn abrir_a_tela_nao_derruba_a_camera() {
    for mbps in [0.6, 0.7, 0.78, 0.9, 1.3, 3.0, 20.0] {
        let (wait, lost) = second_image(cam(Quality::Alta), mbps);
        assert!(wait <= 3 && lost == 0, "{mbps} Mbps: {wait} s, {lost} s");
    }
}

#[test]
fn imagem_parada_ha_5_segundos_tem_motivo_e_so_culpa_a_internet_se_for_ela() {
    let why = |m: Measure| {
        let mut budget = Budget::default();
        let mut last = Plan::default();
        for sec in 0..20 {
            let at = Duration::from_secs(sec);
            let asks = Asks::from([("ana".into(), (both(), m, Some(at)))]);
            last = budget.plan(&asks, at)["ana"];
            assert!(sec >= 5 || !last.stopped, "ainda está começando");
        }
        assert!(last.stopped);
        last.cut
    };
    let measure = |queue_ms, up_bps| Measure {
        queue_ms,
        up_bps,
        ..Measure::default()
    };
    // Sem medida, ou com a banda ainda desconhecida, a internet não tem culpa provada.
    assert_eq!(why(measure(None, None)), Some(CutReason::Held));
    assert_eq!(why(measure(Some(3.0), None)), Some(CutReason::Held));
    let slow = measure(Some(3.0), Some(300_000));
    assert_eq!(why(slow), Some(CutReason::Internet));
    let queued = measure(Some(25.0), None);
    assert_eq!(why(queued), Some(CutReason::Internet));
}

/// Começando com internet boa, ninguém chega a ser dado como parado, nem com oito.
#[test]
fn comecar_nao_e_estar_parado() {
    for people in 1..=8 {
        let mut sim = Sim::new(people, both(), 50.0 * MBPS, true);
        for sec in 0..60 {
            sim.second();
            let stopped = sim.plans.values().any(|p| p.stopped);
            assert!(!stopped, "{people} pessoas, {sec} s");
        }
    }
}

#[test]
fn com_duas_pessoas_a_camera_tambem_chega_logo() {
    for mbps in [1.3, 2.0, 3.0, 20.0] {
        let mut sim = Sim::new(2, screen(Quality::Media), mbps * MBPS, true);
        sim.run(60);
        for path in &mut sim.paths {
            path.ask = both();
        }
        sim.run(2);
        let all = sim.plans.values().all(|p| p.sends.cam != Level::Off);
        assert!(all, "{mbps} Mbps");
    }
}

/// Uma tela parada ou um documento usa bem menos que a taxa. Isso não pode parecer falta de
/// internet, e a imagem não pode ficar presa na leve.
#[test]
fn imagem_que_usa_pouco_tambem_chega_na_melhor() {
    for ask in [cam(Quality::Alta), screen(Quality::Media), both()] {
        for busy in [0.01, 0.1, 0.3, 0.5, 0.7] {
            let mut sim = Sim::new(1, ask, 100.0 * MBPS, true);
            sim.paths[0].busy = busy;
            let secs = sim.until_full(40);
            println!("usa {busy}: tudo em {secs:?} s, {:?}", sim.sent(0));
            assert!(secs.is_some(), "usa {busy}, {ask:?}");
            for _ in 0..180 {
                sim.second();
                assert!(sim.all_full(), "tem que ficar");
            }
            // E quando a tela se mexe toda, segue inteira.
            sim.paths[0].busy = 1.0;
            for _ in 0..60 {
                sim.second();
                assert!(sim.all_full(), "usa {busy}, {ask:?}");
            }
            assert_eq!(sim.slow, (0, 0));
        }
    }
}

/// O mesmo numa internet curta: a tela parada não prova que cabe, e quando ela se mexe a voz não
/// pode pagar por isso.
#[test]
fn tela_parada_que_se_mexe_numa_internet_curta_nao_segura_a_voz() {
    for ask in [screen(Quality::Media), both()] {
        for mbps in [1.0, 2.0, 5.0] {
            let mut sim = Sim::new(1, ask, mbps * MBPS, true);
            let mut stopped = 0;
            for _ in 0..20 {
                sim.paths[0].busy = 0.05;
                sim.run(30);
                sim.paths[0].busy = 1.0;
                for _ in 0..30 {
                    sim.second();
                    stopped += u32::from(sim.plans["p0"].sends.screen == Level::Off);
                }
            }
            println!(
                "{mbps} Mbps: voz {:?}, pior {:.0} ms, {stopped} s sem tela",
                sim.slow,
                sim.worst * 1e3
            );
            assert!(sim.slow.1 <= 500, "{mbps} Mbps: {:?}", sim.slow);
            assert!(sim.slow.0 <= 20 * 500, "{mbps} Mbps: {:?}", sim.slow);
            assert!(stopped <= 20, "{mbps} Mbps: {stopped} s sem tela");
        }
    }
}

/// Quatro telas paradas dividindo a mesma subida, e todas se mexem juntas.
#[test]
fn varias_telas_que_acordam_juntas_nao_seguram_a_voz() {
    for mbps in [2.0, 5.0, 10.0] {
        let mut sim = Sim::new(4, screen(Quality::Media), mbps * MBPS, true);
        for _ in 0..10 {
            for busy in [0.05, 1.0] {
                sim.paths.iter_mut().for_each(|path| path.busy = busy);
                sim.run(30);
            }
        }
        println!(
            "{mbps} Mbps: voz {:?}, pior {:.0} ms",
            sim.slow,
            sim.worst * 1e3
        );
        assert!(sim.slow.1 <= 700, "{mbps} Mbps: {:?}", sim.slow);
        assert!(sim.slow.0 <= 10 * 700, "{mbps} Mbps: {:?}", sim.slow);
    }
}

/// O que muda no caminho a cada minuto.
#[derive(Debug, Clone, Copy, PartialEq)]
enum EachMinute {
    Nothing,
    /// Outro endereço direto da mesma pessoa.
    Address,
    /// Outro caminho, e a banda é medida do zero.
    Path,
}

/// O app inteiro mandando a tela em 1080p pra uma pessoa, com a conta de banda de verdade. `busy`:
/// quanto da taxa a imagem usa em cada segundo. Devolve quantas vezes o aviso de menos qualidade
/// apareceu, em quantos segundos dos últimos 5 minutos a imagem não foi inteira, e a pior espera
/// da voz, em ms.
fn whole_app(mbps: f64, each: EachMinute, secs: u32, busy: impl Fn(u32) -> f64) -> (u32, u32, f64) {
    let mut w = super::media::screen_to_ana();
    let ask = screen(Quality::Alta);
    let full = f64::from(ask.screen.unwrap().bitrate);
    let mut sim = Sim::new(1, ask, mbps * MBPS, true);
    let (mut times, mut less) = (0, 0);
    let mut shown = false;
    for sec in 0..secs {
        if sec % 60 == 59 {
            match each {
                EachMinute::Nothing => {}
                EachMinute::Address => sim.paths[0].band.new_address(),
                EachMinute::Path => sim.paths[0].band = Bandwidth::new(sim.now),
            }
        }
        sim.paths[0].busy = busy(sec);
        let queue = (sim.up_queue / sim.up * 1000.0) as f32;
        let band = &sim.paths[0].band;
        let measure = Measure {
            up_bps: band.measured(),
            up_floor: band.is_floor(sim.now),
            rtt_ms: Some(40.0 + queue),
            queue_ms: Some(queue),
            loss: Some(0.0),
            ..Measure::default()
        };
        w.on(Event::Measure {
            id: "ana".into(),
            measure,
            numbers: links::LinkNumbers::default(),
        });
        w.run(1000);
        let before = std::mem::replace(&mut shown, w.alerts().contains(&ProblemId::VideoReduced));
        times += u32::from(shown && !before);
        let sends = w.sends.get("ana").copied().unwrap_or_default();
        let sound = if sends.screen_sound { 140e3 } else { 0.0 } + VOICE;
        let video = w.cost("ana") - sound;
        less += u32::from(sec + 300 >= secs && (video < full || sends.screen != Level::Good));
        for _ in 0..10 {
            sim.tenth(&[(sound, video)]);
        }
    }
    (times, less, sim.worst * 1e3)
}

#[test]
fn tela_quase_parada_com_internet_boa_fica_inteira_e_sem_aviso() {
    for each in [EachMinute::Nothing, EachMinute::Address, EachMinute::Path] {
        for busy in [0.01, 0.1, 0.3, 0.5] {
            let (times, less, worst) = whole_app(100.0, each, 600, |_| busy);
            println!("usa {busy}, {each:?}: {times} avisos, {less} s com menos, voz {worst:.0} ms");
            assert_eq!((times, less), (0, 0), "usa {busy}, {each:?}");
        }
    }
}

#[test]
fn internet_ruim_de_verdade_segue_avisando_uma_vez() {
    for each in [EachMinute::Nothing, EachMinute::Address, EachMinute::Path] {
        for mbps in [0.8, 1.0, 1.25, 1.5] {
            let (times, less, worst) = whole_app(mbps, each, 600, |_| 1.0);
            println!(
                "{mbps} Mbps, {each:?}: {times} avisos, {less} s com menos, voz {worst:.0} ms"
            );
            assert_eq!((times, less), (1, 300), "{mbps} Mbps, {each:?}");
        }
        // Meio minuto parada, meio minuto se mexendo.
        for mbps in [0.8, 1.0, 1.25, 1.5] {
            let still = |sec| if sec / 30 % 2 == 0 { 0.05 } else { 1.0 };
            let (times, less, worst) = whole_app(mbps, each, 600, still);
            println!("{mbps} Mbps, {each:?}, para e anda: {times} avisos, {less} s com menos, voz {worst:.0} ms");
            assert!(
                (1..=3).contains(&times) && worst < 200.0,
                "{mbps} Mbps, {each:?}"
            );
        }
    }
}
