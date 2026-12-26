//! As contas da conexão, sem rede: banda, fila no caminho, perda e limite de ritmo.
//!
//! A banda é estimada pela fila. Enquanto o que a gente manda cabe na internet da pessoa,
//! os pacotes levam sempre o mesmo tempo. Quando passa, eles começam a esperar em fila no
//! roteador, e a voz espera junto. Por isso a estimativa vai direto pro que está chegando
//! assim que a fila cresce, e o vídeo para até ela esvaziar.
//!
//! A simulação de banda do `jambo-app` usa este arquivo: ele só pode depender do `std`.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// Ritmo do vídeo antes de haver medida.
pub(super) const START_BPS: u64 = 1_000_000;
/// Bem abaixo da imagem mais leve: três pessoas podem estar dividindo uma subida ruim.
const MIN_BPS: u64 = 50_000;
const MAX_BPS: u64 = 60_000_000;

/// O que a voz, as sondas e as confirmações ocupam da banda medida. O resto é do vídeo.
const VOICE_BPS: f64 = 80_000.0;
const LEAST_VIDEO: f64 = 20_000.0;

/// Fila que já pede pra descer.
const BUSY: Duration = Duration::from_millis(40);
/// Com esta fila o vídeo para: só a voz sai, até esvaziar.
const FULL: Duration = Duration::from_millis(100);
/// Com esta o som da tela também dá a vez pra voz.
const TIGHT: Duration = Duration::from_millis(70);
/// E numa internet fraca só volta depois deste tempo sem ela: voltar logo a encheria de novo.
const TIGHT_REST: Duration = Duration::from_secs(3);
pub(super) const WEAK_BPS: u64 = 1_000_000;
/// Abaixo disso o caminho está livre, e dá pra tentar subir.
const FREE: Duration = Duration::from_millis(20);
/// Fila que não cede em tanto tempo com o vídeo segurado não é causada por este app.
const STUBBORN: Duration = Duration::from_secs(2);
/// Com vídeo indo pra mais gente, a fila pode ser do que vai pros outros: espera bem mais.
const STUBBORN_SHARED: Duration = Duration::from_secs(10);
/// Perda que só acontece com o caminho cheio. Wi-Fi ruim perde menos que isso.
const HEAVY_LOSS: f64 = 0.10;

/// Por quanto tempo vale o limite que uma fila, uma perda ou um atraso mostrou.
const LIMIT_STANDS: Duration = Duration::from_secs(10);
/// Até o primeiro limite aparecer, quanto a conta cresce por segundo com o vídeo usando tudo. Com
/// 4 a tela parada acordava em 1 s, e não em 3, mas numa queda de 10 pra 1 Mbps a voz chegava a
/// atrasar 1,1 s, contra 0,5 s (24/12/2026).
const GROWS: f64 = 1.6;
/// Quadros largados com o caminho livre e chegando pouco: por tanto tempo, foi só a imagem que
/// acordou. Mais que isso, é o caminho perdendo pacotes (Wi-Fi ruim), e a conta desce.
const WAKING: Duration = Duration::from_millis(1_500);
/// Sem quadro largado por tanto tempo, a contagem recomeça.
const WAKE_ENDS: Duration = Duration::from_secs(3);
/// Com vídeo saindo, o outro lado responde bem antes disto.
const ANSWERS: Duration = Duration::from_millis(400);

/// Trecho em que a vazão é medida.
const WINDOW_US: u64 = 200_000;
/// Vídeo que precisa ter passado pra a primeira medida valer.
const BIRTH: Duration = Duration::from_millis(400);

/// Quanto dá pra mandar pra uma pessoa.
#[derive(Debug)]
pub(super) struct Bandwidth {
    bps: f64,
    /// Quando o vídeo começou a passar, até haver medida.
    watching: Option<Instant>,
    measured: bool,
    /// Os últimos avisos: relógio de quem recebe, bytes e fila.
    seen: VecDeque<(u64, u64, Duration)>,
    heard: Option<Instant>,
    arrived: f64,
    lowered: Option<Instant>,
    /// Quadros largados com o caminho livre e chegando pouco: o primeiro e o último.
    behind: Option<(Instant, Instant)>,
    /// A fila de agora, já sem a parte que não é nossa.
    queue: Duration,
    /// Quando ela passou de [`TIGHT`] pela última vez.
    tightened: Option<Instant>,
    /// Desde quando o caminho está cheio, e a fila que havia.
    busy: Option<(Instant, Duration)>,
    /// Fila que não é nossa: outro programa usando a internet, ou o caminho ficou mais longo.
    foreign: Duration,
    /// Sai vídeo também pra outra pessoa.
    shared: bool,
}

/// O que a outra ponta contou, já conferido.
#[derive(Debug, Clone, Copy)]
pub(super) struct Heard {
    pub(super) at_us: u64,
    pub(super) bytes: u64,
    pub(super) queue: Duration,
    /// Perda no caminho, de 0 a 1.
    pub(super) loss: f64,
    pub(super) rtt: Duration,
}

impl Bandwidth {
    pub(super) fn new(_now: Instant) -> Self {
        Self {
            bps: START_BPS as f64,
            watching: None,
            measured: false,
            seen: VecDeque::new(),
            heard: None,
            arrived: 0.0,
            lowered: None,
            behind: None,
            queue: Duration::ZERO,
            tightened: None,
            busy: None,
            foreign: Duration::ZERO,
            shared: false,
        }
    }

    /// A conta de agora, medida ou não.
    pub(super) fn bps(&self) -> u64 {
        self.bps as u64
    }

    /// Só depois de passar vídeo por este caminho.
    pub(super) fn measured(&self) -> Option<u64> {
        self.measured.then(|| self.bps())
    }

    /// A medida é só um piso: nada mostrou, há um bom tempo, até onde o caminho vai. A conta não
    /// sobe sem uso, e uma tela parada usa quase nada.
    pub(super) fn is_floor(&self, now: Instant) -> bool {
        let stands = |at| now.saturating_duration_since(at) < LIMIT_STANDS;
        self.measured && !self.lowered.is_some_and(stands)
    }

    /// O ritmo em que o vídeo pode sair agora. Menor que a banda enquanto a fila esvazia, e
    /// zero com ela cheia.
    pub(super) fn pace(&self) -> u64 {
        let over = self.queue.saturating_sub(BUSY).as_secs_f64();
        let room = 1.0 - over / (FULL - BUSY).as_secs_f64();
        let video = (self.bps - VOICE_BPS).max(LEAST_VIDEO);
        (video * room.clamp(0.0, 1.0)) as u64
    }

    /// Só a voz deve sair.
    pub(super) fn is_tight(&self, now: Instant) -> bool {
        let recent = |at| now.saturating_duration_since(at) < TIGHT_REST;
        self.queue >= TIGHT || (self.bps() < WEAK_BPS && self.tightened.is_some_and(recent))
    }

    fn set_queue(&mut self, now: Instant, queue: Duration) {
        self.queue = queue;
        if queue >= TIGHT {
            self.tightened = Some(now);
        }
    }

    /// Sem vídeo saindo, mas ainda de olho na fila: se foi ela que parou o vídeo, soltar agora
    /// a encheria de novo.
    pub(super) fn hold(&mut self, now: Instant, queue: Duration) {
        let busy = self.busy;
        self.rest();
        self.foreign = self.foreign.min(queue);
        self.set_queue(now, queue - self.foreign);
        if self.queue >= BUSY {
            self.busy = busy;
            self.is_stubborn(now, queue);
        }
    }

    /// A fila está cheia e não cede há tanto tempo que não é nossa. Daí em diante só conta o
    /// que passar dela.
    fn is_stubborn(&mut self, now: Instant, whole: Duration) -> bool {
        let (since, first) = *self.busy.get_or_insert((now, self.queue));
        let limit = if self.shared {
            STUBBORN_SHARED
        } else {
            STUBBORN
        };
        if self.queue < first.mul_f64(0.9) {
            // Ainda está esvaziando: é nossa, e a contagem recomeça.
            self.busy = Some((now, self.queue));
        } else if now.saturating_duration_since(since) >= limit {
            self.foreign = whole;
            self.queue = Duration::ZERO;
            self.busy = None;
            return true;
        }
        false
    }

    /// Conta se sai vídeo também pra outra pessoa, pela mesma subida.
    pub(super) fn share(&mut self, shared: bool) {
        self.shared = shared;
    }

    /// Sem vídeo saindo não há o que medir: a estimativa fica como está.
    pub(super) fn rest(&mut self) {
        self.seen.clear();
        self.heard = None;
        self.watching = None;
        self.busy = None;
        self.queue = Duration::ZERO;
    }

    /// Trocou de endereço pela mesma internet: a banda segue valendo, e a fila é medida de novo.
    pub(super) fn new_address(&mut self) {
        self.rest();
        self.foreign = Duration::ZERO;
    }

    /// Um aviso de quem recebe. Só vale com vídeo passando.
    pub(super) fn hear(&mut self, now: Instant, heard: Heard) {
        let past = |at: Option<Instant>| at.map(|at| now.saturating_duration_since(at));
        let step = past(self.heard.replace(now)).unwrap_or_default();
        // Relógio que voltou ou pulou: começa outro trecho.
        if self.seen.back().is_some_and(|(at, ..)| {
            heard.at_us <= *at || heard.at_us.saturating_sub(*at) > 5_000_000
        }) {
            self.seen.clear();
        }
        self.seen.push_back((heard.at_us, heard.bytes, heard.queue));
        while self
            .seen
            .get(1)
            .is_some_and(|(at, ..)| heard.at_us.saturating_sub(*at) >= WINDOW_US)
        {
            self.seen.pop_front();
        }
        self.foreign = self.foreign.min(heard.queue);
        let queue = heard.queue - self.foreign;
        self.set_queue(now, queue);
        let Some(&(at_us, bytes, queue_then)) = self.seen.front() else {
            return;
        };
        let secs = heard.at_us.saturating_sub(at_us) as f64 / 1e6;
        if secs < 0.09 {
            return;
        }
        let arrived = heard.bytes.saturating_sub(bytes) as f64 * 8.0 / secs;
        self.arrived = arrived;

        if !self.measured {
            let since = *self.watching.get_or_insert(now);
            if queue >= BUSY {
                self.measured = true;
                self.lower(now, arrived * 0.85);
            } else if now.saturating_duration_since(since) >= BIRTH {
                self.measured = true;
                // Já saía nesse ritmo sem fila nenhuma. Se passou pouco, foi a imagem que usou pouco.
                self.set((arrived * 2.0).max(self.bps));
            }
            return;
        }

        let lowered = past(self.lowered);
        if queue < BUSY {
            self.busy = None;
        }
        if queue >= BUSY {
            let first = self.busy.map_or(queue, |(_, first)| first);
            // Quanto a fila cresceu no trecho diz quanto saiu além do que passou. O que
            // chegou, então, é o que o caminho aguenta.
            let grew = heard.queue.as_secs_f64() - queue_then.as_secs_f64();
            let sending = (secs - grew).max(0.01);
            if grew >= sending * 0.1 {
                self.busy.get_or_insert((now, queue));
                if lowered.is_none_or(|t| t >= Duration::from_millis(100)) {
                    let sent = arrived * secs / sending;
                    // Mandando pouco, a fila pode ser de outro programa: não há prova.
                    let least = if sent < self.bps * 0.5 { 0.6 } else { 0.0 };
                    self.lower(now, (arrived * 0.85).max(self.bps * least));
                }
            } else if self.is_stubborn(now, heard.queue) {
                // Volta ao ritmo de antes.
            } else if queue >= first.mul_f64(0.9)
                && lowered.is_none_or(|t| t >= Duration::from_millis(500))
            {
                self.lower(now, self.bps * 0.85);
            }
        } else if heard.loss > HEAVY_LOSS {
            let turn = heard
                .rtt
                .clamp(Duration::from_millis(50), Duration::from_millis(500));
            if lowered.is_none_or(|t| t >= turn * 2) {
                self.lower(now, (self.bps * 0.85).max(arrived * 0.85));
            }
        } else if queue <= FREE && arrived > self.pace() as f64 * 0.5 {
            // Só sobe se o que já tem está sendo usado: sem isso não há prova. Conta contra o
            // ritmo do vídeo, e não a banda inteira: perto do fundo a parte da voz é a maior. Depois de
            // descer, começa devagar e acelera enquanto nada reclamar.
            let per_sec = match lowered {
                Some(t) => (1.05 + 0.03 * t.as_secs_f64()).min(1.5),
                None => GROWS,
            };
            self.set(self.bps * per_sec.powf(step.as_secs_f64().min(1.0)));
        }
    }

    /// Um quadro atrasou tanto que foi abandonado. Se acabou de descer, é o app que ainda não
    /// acompanhou. E sem limite conhecido, com o caminho respondendo e livre, foi o ritmo daqui que
    /// ainda não tinha crescido, a não ser que siga chegando bem menos que ele.
    pub(super) fn late(&mut self, now: Instant, _rtt: Duration) {
        let recent = self
            .lowered
            .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(2));
        let answers = |at| now.saturating_duration_since(at) < ANSWERS;
        let ours = self.is_floor(now) && self.queue <= FREE && self.heard.is_some_and(answers);
        if recent || (ours && self.is_waking(now)) {
            return;
        }
        self.behind = None;
        self.lower(now, (self.bps * 0.7).max(self.arrived * 0.85));
    }

    /// O que chega acompanha o ritmo daqui, ou a imagem acordou agora mesmo.
    fn is_waking(&mut self, now: Instant) -> bool {
        if self.arrived >= self.pace() as f64 * 0.8 {
            self.behind = None;
            return true;
        }
        let since = match self.behind {
            Some((since, last)) if now.saturating_duration_since(last) < WAKE_ENDS => since,
            _ => now,
        };
        self.behind = Some((since, now));
        now.saturating_duration_since(since) < WAKING
    }

    fn lower(&mut self, now: Instant, bps: f64) {
        if bps < self.bps {
            self.set(bps);
        }
        self.lowered = Some(now);
    }

    fn set(&mut self, bps: f64) {
        self.bps = bps.clamp(MIN_BPS as f64, MAX_BPS as f64);
    }
}

/// O vídeo que saiu e ainda não se sabe se chegou. Cada sonda marca quanto já tinha saído;
/// quando o eco dela volta, tudo o que saiu antes já passou.
#[derive(Debug, Default)]
pub(super) struct Flight {
    out: u64,
    past: u64,
    /// Sondas sem eco: a hora e o que já tinha saído.
    probes: VecDeque<(u64, u64)>,
    pub(super) last_out: Option<Instant>,
    /// A menor ida e volta deste período e a do anterior, em microssegundos.
    lowest: Option<u64>,
    before: Option<u64>,
    turned_us: u64,
}

/// Folga além da ida e volta: o tempo entre duas sondas e um engasgo do Windows.
const FLIGHT_SLACK_US: u64 = 35_000;
/// Eco atrasado mais que isso já é sinal de fila, antes de ele chegar.
const OVERDUE_US: u64 = 50_000;
/// De quanto em quanto tempo a menor ida e volta é medida de novo.
const TURN_PERIOD_US: u64 = 5_000_000;
/// A ida e volta de antes do primeiro eco.
const FIRST_TURN_US: u64 = 100_000;
/// Sempre cabe um pacote.
const MIN_FLIGHT: u64 = 1_200;

impl Flight {
    pub(super) fn sent(&mut self, now: Instant, bytes: usize) {
        self.out = self.out.saturating_add(bytes as u64);
        self.last_out = Some(now);
    }

    pub(super) fn probe(&mut self, sent_us: u64) {
        if self.probes.len() >= 512 {
            self.probes.pop_front();
        }
        self.probes.push_back((sent_us, self.out));
    }

    /// Voltou o eco de uma sonda. Devolve se ela era mesmo daqui.
    pub(super) fn echo(&mut self, sent_us: u64, now_us: u64) -> bool {
        let Some(at) = self.probes.iter().position(|(t, _)| *t == sent_us) else {
            return false;
        };
        for (_, out) in self.probes.drain(..=at) {
            self.past = out;
        }
        if now_us.saturating_sub(self.turned_us) >= TURN_PERIOD_US {
            self.turned_us = now_us;
            self.before = self.lowest.take();
        }
        let turn = now_us.saturating_sub(sent_us);
        self.lowest = Some(self.lowest.map_or(turn, |low| low.min(turn)));
        true
    }

    /// Trocou de caminho: a ida e volta é outra, e o que ficou no antigo não conta.
    pub(super) fn new_path(&mut self) {
        self.past = self.out;
        self.probes.clear();
        (self.lowest, self.before) = (None, None);
    }

    /// A ida e volta com o caminho vazio.
    fn turn_us(&self) -> u64 {
        let turns = self.lowest.into_iter().chain(self.before);
        turns.min().unwrap_or(FIRST_TURN_US)
    }

    /// Cabe mais, mandando a `bps`?
    pub(super) fn has_room(&self, bps: u64, now_us: u64) -> bool {
        let turn = self.turn_us();
        let overdue = self
            .probes
            .front()
            .is_some_and(|(sent, _)| now_us.saturating_sub(*sent) > turn + OVERDUE_US);
        // O app usa até 80% da banda: um pouco mais que isso basta.
        let most = bps as f64 * 0.85 / 8.0 * (turn + FLIGHT_SLACK_US) as f64 / 1e6;
        let flying = self.out.saturating_sub(self.past);
        flying < MIN_FLIGHT || (!overdue && flying < most as u64)
    }
}

/// Trecho em que o que saiu é comparado com o que chegou.
const REACH_US: u64 = 1_000_000;
/// Com menos que isto no trecho, um pacote só pareceria muito.
const REACH_LEAST: u64 = 15_000;

/// O que não chegou mesmo: compara o que tinha saído em cada sonda com o que a outra ponta já
/// tinha recebido dela. O iroh também conta como perdido o que só chegou fora de ordem ou um
/// pouco tarde, e num Wi-Fi ruim isso parecia uma internet cheia: a imagem ia até o fundo.
#[derive(Debug, Default)]
pub(super) struct ReachMeter {
    /// Sondas sem eco: a hora e o que já tinha saído.
    probes: VecDeque<(u64, u64)>,
    /// Sondas que voltaram: a hora, o que tinha saído e o que tinha chegado.
    marks: VecDeque<(u64, u64, u64)>,
}

impl ReachMeter {
    pub(super) fn probe(&mut self, sent_us: u64, out: u64) {
        if self.probes.len() >= 512 {
            self.probes.pop_front();
        }
        self.probes.push_back((sent_us, out));
    }

    pub(super) fn echo(&mut self, sent_us: u64, arrived: u64) {
        let Some(at) = self.probes.iter().position(|(t, _)| *t == sent_us) else {
            return;
        };
        let Some((_, out)) = self.probes.drain(..=at).next_back() else {
            return;
        };
        self.marks.push_back((sent_us, out, arrived));
        while self
            .marks
            .get(1)
            .is_some_and(|(at, ..)| sent_us.saturating_sub(*at) >= REACH_US)
        {
            self.marks.pop_front();
        }
    }

    /// A parte que não chegou no último trecho, de 0 a 1.
    pub(super) fn loss(&self) -> f64 {
        let (Some(first), Some(last)) = (self.marks.front(), self.marks.back()) else {
            return 0.0;
        };
        let out = last.1.saturating_sub(first.1);
        if out < REACH_LEAST {
            return 0.0;
        }
        let missing = out.saturating_sub(last.2.saturating_sub(first.2));
        missing as f64 / out as f64
    }
}

/// Mede a fila no caminho pela diferença entre a hora de saída e a de chegada. Os relógios
/// não são os mesmos, então o que vale é quanto a diferença passou da menor já vista.
#[derive(Debug, Default)]
pub(super) struct QueueMeter {
    /// A menor diferença já vista, em microssegundos, e quando.
    lowest: Option<(f64, Instant)>,
    recent: [u32; 3],
    count: usize,
}

/// Quanto a menor diferença sobe sozinha: 30 ms por minuto. Acompanha um relógio que anda mais
/// rápido que o outro e um caminho que ficou mais longo, sem esquecer uma fila parada.
const DRIFT: f64 = 500e-6;

impl QueueMeter {
    pub(super) fn add(&mut self, now: Instant, sent_us: u64, arrived_us: u64) {
        let gap = i64::try_from(arrived_us)
            .unwrap_or(i64::MAX)
            .saturating_sub(i64::try_from(sent_us).unwrap_or(i64::MAX));
        let gap = gap as f64;
        let base = self.lowest.map_or(gap, |(low, at)| {
            let passed = now.saturating_duration_since(at).as_micros() as f64;
            gap.min(low + passed * DRIFT)
        });
        self.lowest = Some((base, now));
        self.recent[self.count % 3] = (gap - base).clamp(0.0, 60e6) as u32;
        self.count = self.count.wrapping_add(1);
    }

    /// Já dá pra acreditar no que ela diz.
    pub(super) fn is_ready(&self) -> bool {
        self.count >= 3
    }

    /// A menor das três últimas. Um PC ocupado só atrasa as medidas, nunca adianta: a menor é a
    /// que menos tem de Windows e mais tem de fila.
    pub(super) fn queue_us(&self) -> u32 {
        self.recent.into_iter().min().unwrap_or(0)
    }
}

/// Quanto o tempo de viagem varia de um pacote pro outro, pela conta do RTP (RFC 3550): cada
/// diferença entra com peso de 1/16. Os relógios dos dois não precisam bater.
#[derive(Debug, Default)]
pub(super) struct JitterMeter {
    epoch: Option<u16>,
    /// Chegada menos saída do último, em µs.
    last: i64,
    heard: u32,
    us: f64,
}

impl JitterMeter {
    pub(super) fn add(&mut self, epoch: u16, sent_us: u64, now_us: u64) {
        let took = now_us.wrapping_sub(sent_us) as i64;
        if self.epoch == Some(epoch) {
            // Um valor absurdo de quem manda não pode estragar a conta por minutos.
            let step = took.wrapping_sub(self.last).unsigned_abs().min(1_000_000);
            self.us += (step as f64 - self.us) / 16.0;
            self.heard = self.heard.saturating_add(1);
        } else {
            *self = Self {
                epoch: Some(epoch),
                ..Self::default()
            };
        }
        self.last = took;
    }

    /// Só depois de meio segundo de voz.
    pub(super) fn get(&self) -> Option<Duration> {
        (self.heard >= 25).then(|| Duration::from_micros(self.us as u64))
    }
}

/// Som perdido, pelos buracos na sequência.
#[derive(Debug, Default)]
pub(super) struct LossMeter {
    epoch: Option<u16>,
    highest: u32,
    expected: u32,
    received: u32,
}

impl LossMeter {
    pub(super) fn add(&mut self, epoch: u16, seq: u32) {
        if self.epoch != Some(epoch) {
            self.epoch = Some(epoch);
            self.highest = seq;
            self.expected = self.expected.saturating_add(1);
        } else if seq > self.highest {
            // Um salto enorme é defeito de quem manda, não perda.
            self.expected = self
                .expected
                .saturating_add((seq - self.highest).min(1_000));
            self.highest = seq;
        }
        self.received = self.received.saturating_add(1);
    }

    /// A perda desde a última pergunta, de 0 a 1. `None` se não era pra chegar nada.
    pub(super) fn take(&mut self) -> Option<f64> {
        let (expected, received) = (self.expected, self.received);
        self.expected = 0;
        self.received = 0;
        let lost = expected.saturating_sub(received);
        (expected > 0).then(|| f64::from(lost) / f64::from(expected))
    }
}

/// Deixa passar tantos por segundo, com folga pra uma rajada.
#[derive(Debug)]
pub(super) struct RateLimit {
    per_sec: f64,
    burst: f64,
    left: f64,
    at: Instant,
}

impl RateLimit {
    pub(super) fn new(per_sec: u32, burst: u32, now: Instant) -> Self {
        Self {
            per_sec: per_sec.into(),
            burst: burst.into(),
            left: burst.into(),
            at: now,
        }
    }

    pub(super) fn allow(&mut self, now: Instant) -> bool {
        let passed = now.saturating_duration_since(self.at).as_secs_f64();
        self.at = now;
        self.left = (self.left + passed * self.per_sec).min(self.burst);
        if self.left < 1.0 {
            return false;
        }
        self.left -= 1.0;
        true
    }
}

/// Espalha o vídeo no tempo: um quadro-chave inteiro de uma vez encheria a fila do roteador
/// na frente da voz.
#[derive(Debug)]
pub(super) struct Pacer {
    free_at: Instant,
}

/// O relógio do Windows acorda a cada 15 ms: deixa passar o que caberia nesse tempo.
const PACER_SLACK: Duration = Duration::from_millis(16);

/// O ritmo pode melhorar logo: não marca a próxima vez mais longe que isso, em segundos.
const MAX_REST: f64 = 0.5;

impl Pacer {
    pub(super) fn new(now: Instant) -> Self {
        Self { free_at: now }
    }

    /// Reserva a vez de `bytes` e diz quando eles podem sair.
    pub(super) fn reserve(&mut self, now: Instant, bytes: usize, bps: u64) -> Instant {
        let earliest = now.checked_sub(PACER_SLACK).unwrap_or(now);
        let start = self.free_at.max(earliest);
        let secs = bytes as f64 * 8.0 / bps.max(1) as f64;
        self.free_at = start + Duration::from_secs_f64(secs.min(MAX_REST));
        start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: Duration = Duration::from_millis(5);

    /// Um caminho de mentira, com as contas ligadas como em `link`: sonda e eco a cada
    /// 25 ms, ritmo, limite do que está em trânsito e o vídeo a 80% da banda.
    struct Path {
        start: Instant,
        now: Instant,
        band: Bandwidth,
        meter: QueueMeter,
        flight: Flight,
        limit: f64,
        /// Quanto o app manda por segundo. `None`: 80% da banda.
        app: Option<f64>,
        /// O último quadro largado por atraso.
        dropped: Option<Instant>,
        /// Espera que não é culpa daqui.
        extra: Duration,
        queue_bits: f64,
        waiting_bits: f64,
        arrived: u64,
        heard: Option<Instant>,
        /// (quando chega, hora da sonda, relógio e bytes de quem recebeu)
        echoes: VecDeque<(Instant, u64, u64, u64)>,
        /// Espera da voz no roteador, em ms, a cada passo.
        waits: Vec<f64>,
    }

    impl Path {
        fn new(limit: f64) -> Self {
            let start = Instant::now();
            Self {
                start,
                now: start,
                band: Bandwidth::new(start),
                meter: QueueMeter::default(),
                flight: Flight::default(),
                limit,
                app: None,
                dropped: None,
                extra: Duration::ZERO,
                queue_bits: 0.0,
                waiting_bits: 0.0,
                arrived: 0,
                heard: None,
                echoes: VecDeque::new(),
                waits: Vec::new(),
            }
        }

        fn us(&self, at: Instant) -> u64 {
            (at - self.start).as_micros() as u64
        }

        fn run(&mut self, secs: f64, video: bool) {
            let one_way = Duration::from_millis(20);
            for n in 0..(secs / STEP.as_secs_f64()) as u32 {
                self.now += STEP;
                let step = STEP.as_secs_f64();
                self.queue_bits += 64e3 * step;
                if video {
                    let band = self.band.measured().map_or(300e3, |b| b as f64 * 0.8);
                    let rate = self.app.unwrap_or(band);
                    // Mais que 1 s esperando é largado.
                    self.waiting_bits += rate * step;
                    if self.waiting_bits > rate {
                        self.waiting_bits = rate;
                        let since = self.dropped.map(|at| self.now - at);
                        if self.app.is_some()
                            && since.is_none_or(|t| t >= Duration::from_millis(400))
                        {
                            self.dropped = Some(self.now);
                            self.band.late(self.now, 2 * one_way);
                        }
                    }
                    let pace = self.band.pace();
                    if pace > 0 && self.flight.has_room(self.band.bps(), self.us(self.now)) {
                        let go = self.waiting_bits.min(pace as f64 * step);
                        self.waiting_bits -= go;
                        self.queue_bits += go;
                        self.flight.sent(self.now, (go / 8.0) as usize);
                    }
                }
                let out = self.queue_bits.min(self.limit * step);
                self.queue_bits -= out;
                self.arrived += (out / 8.0) as u64;
                let wait = Duration::from_secs_f64(self.queue_bits / self.limit);
                self.waits.push(wait.as_secs_f64() * 1e3);
                if n % 5 == 0 {
                    let (sent, there) = (self.us(self.now), self.now + one_way + self.extra + wait);
                    self.flight.probe(sent);
                    let bytes = self.arrived + (self.queue_bits / 8.0) as u64;
                    self.echoes.push_back((
                        there + one_way,
                        sent,
                        self.us(there) + 7_000_000,
                        bytes,
                    ));
                }
                while self.echoes.front().is_some_and(|(at, ..)| *at <= self.now) {
                    let Some((_, sent, there, bytes)) = self.echoes.pop_front() else {
                        break;
                    };
                    assert!(self.flight.echo(sent, self.us(self.now)));
                    self.meter.add(self.now, sent, there);
                    let queue = Duration::from_micros(self.meter.queue_us().into());
                    let rtt = Duration::from_micros(self.us(self.now) - sent);
                    if !video {
                        self.band.rest();
                    } else if self
                        .heard
                        .is_none_or(|at| self.now - at >= Duration::from_millis(90))
                    {
                        self.heard = Some(self.now);
                        let heard = Heard {
                            at_us: there,
                            bytes,
                            queue,
                            loss: 0.0,
                            rtt,
                        };
                        self.band.hear(self.now, heard);
                    }
                }
            }
        }

        /// Esperas da voz desde a última pergunta, em ms: a 95ª de cada 100, a pior, e até
        /// quantos segundos do começo alguma passou de 100.
        fn waits(&mut self) -> (f64, f64, f64) {
            let all = std::mem::take(&mut self.waits);
            let last = all.iter().rposition(|w| *w > 100.0).map_or(0, |n| n + 1);
            let mut sorted = all.clone();
            sorted.sort_by(f64::total_cmp);
            let p95 = sorted[(sorted.len() - 1) * 95 / 100];
            let worst = sorted[sorted.len() - 1];
            (p95, worst, last as f64 * STEP.as_secs_f64())
        }
    }

    #[test]
    fn a_banda_nasce_do_que_passou_e_sobe_ate_o_que_cabe() {
        let mut path = Path::new(10e6);
        path.run(1.5, false);
        assert_eq!(path.band.measured(), None, "só com voz não há medida");
        path.run(0.3, true);
        assert_eq!(path.band.measured(), None);
        path.run(0.5, true);
        let first = path.band.measured().unwrap();
        assert!((400_000..1_600_000).contains(&first), "{first}");
        path.run(15.0, true);
        let grown = path.band.bps();
        assert!((8_000_000..14_500_000).contains(&grown), "{grown}");
        let (p95, worst, _) = path.waits();
        assert!(p95 < 60.0 && worst < 150.0, "{p95} {worst}");
    }

    /// Num Wi-Fi que perde pacotes, passa bem menos que a banda e sem fila nenhuma. Insistir na
    /// qualidade cheia largava quadro atrás de quadro.
    #[test]
    fn caminho_que_perde_pacotes_nao_e_chamado_de_livre() {
        let mut path = Path::new(12e6);
        path.app = Some(4e6);
        path.run(20.0, true);
        assert!(path.band.is_floor(path.now) && path.band.bps() > 4_000_000);
        // Agora só passa 1,2 Mbps, e um quadro é largado a cada 400 ms.
        path.app = Some(1.2e6);
        for _ in 0..20 {
            path.run(0.4, true);
            path.band.late(path.now, Duration::from_millis(40));
        }
        let bps = path.band.bps();
        assert!(!path.band.is_floor(path.now), "segue dizendo que cabe mais");
        assert!((1_000_000..3_000_000).contains(&bps), "{bps}");
    }

    /// Já a tela que acorda larga um quadro ou dois antes de o ritmo crescer, e isso não é limite.
    #[test]
    fn tela_que_acorda_e_larga_um_quadro_nao_perde_a_banda() {
        let mut path = Path::new(50e6);
        path.app = Some(30e3);
        path.run(30.0, true);
        let before = path.band.bps();
        for _ in 0..3 {
            path.run(0.4, true);
            path.band.late(path.now, Duration::from_millis(40));
        }
        assert!(path.band.is_floor(path.now) && path.band.bps() >= before);
        // Um de vez em quando também não.
        for _ in 0..5 {
            path.run(4.0, true);
            path.band.late(path.now, Duration::from_millis(40));
        }
        assert!(path.band.is_floor(path.now) && path.band.bps() >= before);
    }

    #[test]
    fn quando_a_internet_piora_a_voz_volta_ao_normal_em_3_segundos() {
        for limit in [2e6, 1e6, 0.5e6] {
            let mut path = Path::new(10e6);
            path.run(20.0, true);
            path.waits();
            path.limit = limit;
            path.run(20.0, true);
            let (p95, worst, back) = path.waits();
            println!(
                "10 -> {} Mbps: p95 {p95:.0}, pior {worst:.0} ms, volta em {back:.1} s",
                limit / 1e6
            );
            if limit >= 1e6 {
                assert!(p95 < 300.0 && back < 3.0, "{limit}: {p95} {worst} {back}");
            }
            let bps = path.band.bps() as f64;
            assert!((limit * 0.4..limit * 1.6).contains(&bps), "{limit}: {bps}");
            // E volta a crescer quando a internet melhora.
            path.limit = 10e6;
            path.run(25.0, true);
            assert!(path.band.bps() > 7_000_000, "{}", path.band.bps());
        }
    }

    /// Uma tela parada usa quase nada, e isso não é a internet: a conta não pode dizer que é. E
    /// quando a tela se mexe, a banda aparece logo, sem a voz esperar por isso.
    #[test]
    fn tela_parada_nao_vira_limite_e_acorda_logo() {
        for (mbps, soon) in [(1.0, 0.5e6), (2.0, 1.0e6), (5.0, 2.0e6), (100.0, 2.0e6)] {
            let mut path = Path::new(mbps * 1e6);
            path.app = Some(30e3);
            path.run(60.0, true);
            assert!(path.band.is_floor(path.now), "{mbps}: nada mostrou limite");
            path.waits();
            path.app = Some(4.5e6);
            path.run(2.0, true);
            let bps = path.band.bps() as f64;
            path.run(8.0, true);
            let found = !path.band.is_floor(path.now);
            let (p95, worst, back) = path.waits();
            println!("{mbps} Mbps: {bps:.0} em 2 s, voz p95 {p95:.0}, pior {worst:.0} ms, até {back:.1} s");
            assert!(bps >= soon, "{mbps}: {bps}");
            assert!(found || mbps > 2.0, "{mbps}: não achou o limite");
            assert!(
                p95 < 100.0 && worst < 160.0 && back < 2.0,
                "{mbps}: {p95} {worst} {back}"
            );
        }
    }

    #[test]
    fn fila_que_nao_e_nossa_nao_leva_a_imagem_embora() {
        for (extra, secs) in [(80, 10.0), (300, 25.0)] {
            let mut path = Path::new(10e6);
            path.run(20.0, true);
            let before = path.band.bps();
            path.extra = Duration::from_millis(extra);
            path.run(secs, true);
            let after = path.band.bps();
            println!("{extra} ms a mais: {before} -> {after}");
            assert!(after > before / 4, "{extra} ms: {before} caiu pra {after}");
            assert!(path.band.pace() > before / 4, "o vídeo ficou parado");
        }
    }

    #[test]
    fn fila_parada_nao_e_esquecida() {
        let start = Instant::now();
        let mut meter = QueueMeter::default();
        for n in 0..3_000u64 {
            let queue = if n < 60 { 0 } else { 1_000_000 };
            let at = n * 100_000;
            meter.add(start + Duration::from_micros(at), at, at + 30_000 + queue);
            if n > 62 {
                let queue = meter.queue_us();
                assert!(queue > 840_000, "{queue} em {} s", n / 10);
            }
        }
    }

    /// Com vídeo indo pra mais gente, a fila pode ser do que vai pros outros.
    #[test]
    fn fila_de_uma_subida_dividida_demora_mais_pra_ser_dos_outros() {
        for (shared, least, most) in [(false, 1.0, 4.0), (true, 9.0, 13.0)] {
            let mut path = Path::new(10e6);
            path.run(20.0, true);
            path.band.share(shared);
            path.extra = Duration::from_millis(300);
            path.run(1.0, true);
            assert_eq!(path.band.pace(), 0);
            let mut secs = 1.0;
            while path.band.pace() == 0 {
                path.run(0.1, true);
                secs += 0.1;
            }
            assert!((least..most).contains(&secs), "{shared}: {secs:.1} s");
        }
    }

    #[test]
    fn so_com_voz_a_estimativa_nao_muda() {
        let mut path = Path::new(10e6);
        path.run(10.0, true);
        let before = path.band.measured();
        path.run(400.0, false);
        assert_eq!(path.band.measured(), before);
    }

    #[test]
    fn o_que_esta_em_transito_tem_limite() {
        let now = Instant::now();
        let mut flight = Flight::default();
        flight.probe(0);
        assert!(flight.echo(0, 65_000));
        // 6,8 Mbps por 100 ms são 85 KB.
        flight.probe(1);
        while flight.has_room(8_000_000, 1) {
            flight.sent(now, 1_000);
        }
        assert_eq!(flight.out, 85_000);
        flight.probe(2);
        assert!(!flight.echo(3, 65_000), "um eco inventado não vale");
        assert!(flight.echo(1, 65_001) && !flight.has_room(8_000_000, 65_001));
        assert!(flight.echo(2, 65_002) && flight.has_room(8_000_000, 65_002));
        assert!(!flight.echo(2, 65_002), "nem repetido");
        // Com o eco atrasado, segura antes de saber por quê. Um pouco sempre passa.
        flight.probe(100_000);
        assert!(flight.has_room(8_000_000, 220_000));
        flight.sent(now, 4_000);
        assert!(!flight.has_room(8_000_000, 220_000));
    }

    #[test]
    fn numeros_absurdos_nao_quebram_as_contas() {
        let now = Instant::now();
        let mut band = Bandwidth::new(now);
        let mut queue = QueueMeter::default();
        let mut loss = LossMeter::default();
        for n in [0, u64::MAX, 1, u64::MAX / 2, u64::MAX, 0] {
            band.hear(
                now,
                Heard {
                    at_us: n,
                    bytes: u64::MAX - n,
                    queue: Duration::from_micros(n),
                    loss: 1.0,
                    rtt: Duration::MAX,
                },
            );
            queue.add(now, n, u64::MAX - n);
            loss.add(n as u16, n as u32);
        }
        assert!((MIN_BPS..=MAX_BPS).contains(&band.bps()));
        assert!(band.pace() <= MAX_BPS);
        assert!(queue.queue_us() <= 60_000_000);
        assert!((0.0..=1.0).contains(&loss.take().unwrap()));
    }

    /// Sondas a cada 25 ms com 3 pacotes de 1.200 bytes entre elas, e o que chegou de cada trecho.
    fn reach(turns: u64, arrives: impl Fn(u64) -> u64) -> ReachMeter {
        let mut meter = ReachMeter::default();
        let mut got = 0;
        for n in 0..turns {
            meter.probe(n * 25_000, n * 3_600);
            meter.echo(n * 25_000, got);
            got += arrives(n);
        }
        meter
    }

    #[test]
    fn so_e_perda_o_que_nao_chegou() {
        assert_eq!(reach(100, |_| 3_600).loss(), 0.0);
        // Um pacote de cada trecho só chega no seguinte.
        let late = reach(100, |n| if n % 2 == 0 { 2_400 } else { 4_800 });
        assert!(late.loss() < 0.02, "{}", late.loss());
        let half = reach(100, |n| if n % 2 == 0 { 0 } else { 3_600 });
        assert!((0.45..0.55).contains(&half.loss()), "{}", half.loss());
        // A perda de antes do trecho não conta mais.
        let over = reach(200, |n| if n < 100 { 0 } else { 3_600 });
        assert_eq!(over.loss(), 0.0);
        // Pouca coisa passou: um pacote só pareceria muito.
        assert_eq!(reach(4, |_| 0).loss(), 0.0);
        assert_eq!(ReachMeter::default().loss(), 0.0);
    }

    #[test]
    fn eco_inventado_nao_muda_a_perda() {
        let mut meter = reach(100, |_| 3_600);
        meter.echo(7, 0);
        assert_eq!(meter.loss(), 0.0);
        for (n, got) in [(100, u64::MAX), (101, 0), (102, u64::MAX)] {
            meter.probe(n * 25_000, n * 3_600);
            meter.echo(n * 25_000, got);
            assert!((0.0..=1.0).contains(&meter.loss()));
        }
    }

    #[test]
    fn a_fila_e_o_que_passou_da_menor_diferenca() {
        let now = Instant::now();
        let mut queue = QueueMeter::default();
        // Relógio do outro lado 5 s atrás.
        for (n, extra) in [0, 0, 0, 30_000, 30_000, 0, 30_000, 30_000, 30_000]
            .into_iter()
            .enumerate()
        {
            let sent = n as u64 * 100_000;
            queue.add(now, sent, sent + 5_000_000 + extra);
            if n < 8 {
                assert_eq!(queue.queue_us(), 0, "um engasgo curto não é fila");
            }
        }
        assert_eq!(queue.queue_us(), 30_000);
    }

    #[test]
    fn a_banda_sai_do_fundo_quando_o_caminho_esta_livre() {
        let start = Instant::now();
        let mut band = Bandwidth::new(start);
        band.measured = true;
        band.lower(start, 0.0);
        assert_eq!(band.bps(), MIN_BPS);
        let (mut bytes, mut secs) = (0.0, 0.0);
        while band.bps() < 1_000_000 {
            secs += 0.1;
            assert!(secs < 25.0, "parou em {} bps", band.bps());
            // O app manda até 80% da banda, e sai no máximo o que o ritmo deixa.
            let app = (band.bps() as f64 * 0.8).max(150_000.0);
            bytes += app.min(band.pace() as f64) / 8.0 * 0.1;
            let heard = Heard {
                at_us: (secs * 1e6) as u64,
                bytes: bytes as u64,
                queue: Duration::ZERO,
                loss: 0.0,
                rtt: Duration::from_millis(40),
            };
            band.hear(start + Duration::from_secs_f64(secs), heard);
        }
        println!("do fundo a 1 Mbps em {secs:.0} s");
    }

    #[test]
    fn a_variacao_nao_depende_do_relogio_nem_da_pausa() {
        let run = |wobble: u64, skew: u64| {
            let mut jitter = JitterMeter::default();
            for n in 0..200u64 {
                // Uma pausa de 5 s no meio da conversa não é variação.
                let sent = n * 20_000 + if n > 100 { 5_000_000 } else { 0 };
                let late = if n % 2 == 0 { wobble } else { 0 };
                jitter.add(1, sent.wrapping_add(skew), sent + 30_000 + late);
                assert_eq!(jitter.get().is_some(), n >= 25);
            }
            jitter.get().unwrap().as_millis()
        };
        assert_eq!(run(0, 0), 0);
        assert!((9..=10).contains(&run(10_000, 0)));
        assert_eq!(run(10_000, 0), run(10_000, u64::MAX - 5_000_000));
        let mut wild = JitterMeter::default();
        for n in 0..40 {
            wild.add(1, if n % 2 == 0 { u64::MAX } else { 0 }, n);
            wild.add(1, u64::MAX / 2, 0);
        }
        assert!(wild.get().unwrap() <= Duration::from_secs(1));
        wild.add(2, 0, 0);
        assert_eq!(wild.get(), None, "época nova recomeça a conta");
    }

    #[test]
    fn perda_conta_os_buracos_e_nao_a_troca_de_ordem() {
        let mut loss = LossMeter::default();
        for seq in [10, 11, 13, 12, 14] {
            loss.add(1, seq);
        }
        assert_eq!(loss.take(), Some(0.0));
        for seq in [15, 17, 18, 19] {
            loss.add(1, seq);
        }
        assert_eq!(loss.take(), Some(0.2));
        assert_eq!(loss.take(), None);
        loss.add(2, 0);
        assert_eq!(loss.take(), Some(0.0), "época nova recomeça a conta");
    }

    #[test]
    fn o_ritmo_segura_o_excesso() {
        let now = Instant::now();
        let mut limit = RateLimit::new(50, 100, now);
        assert_eq!((0..500).filter(|_| limit.allow(now)).count(), 100);
        let later = now + Duration::from_secs(1);
        assert_eq!((0..500).filter(|_| limit.allow(later)).count(), 50);

        let mut pacer = Pacer::new(now);
        // 100 KB a 8 Mbps levam 100 ms.
        for _ in 0..10 {
            pacer.reserve(now, 10_000, 8_000_000);
        }
        let next = pacer.reserve(now, 1, 8_000_000);
        assert_eq!(next.saturating_duration_since(now).as_millis(), 100);
    }
}
