//! A fila de recepção de uma pessoa, ou do som de uma tela.
//!
//! Os pacotes chegam fora de ordem, aos trancos, e alguns nunca chegam. A fila põe em
//! ordem, disfarça o que faltou e espera só o bastante pra não picotar: a espera cresce
//! quando a rede piora e encolhe quando ela melhora. A mesma conta corrige o relógio
//! dos dois PCs, que nunca anda igual.
//!
//! Roda na thread do som: depois de criada, não aloca, não trava e não escreve no log.
//! As horas aqui são em quadros (48 mil por segundo).

use crate::{
    codec::{Decoder, Kind, MAX_PACKET},
    level::{power, repair},
    pcm::{frames, BLOCK, PACKET, RATE},
};

const fn from_ms(ms: i64) -> i64 {
    ms * RATE as i64 / 1_000
}

/// Quanto som novo cada pacote traz.
const STEP: i64 = PACKET as i64;

/// Quantos pacotes cabem esperando: mais de 1 s.
const SLOTS: usize = 64;

/// Quadros já descomprimidos que cabem. Potência de 2.
const SIZE: usize = 4_096;

/// Até quantos pacotes seguidos são inventados. Os três primeiros saem inteiros; depois
/// disso o volume desce, porque uma sílaba esticada vira zumbido.
const MAX_HIDDEN: u32 = 5;
const HIDDEN_LOUD: u32 = 3;

/// Um buraco maior que isto não é disfarçado: a fila espera e recomeça.
const MAX_GAP: i64 = from_ms(200);

/// Mais atrasado que o ideal por isto, pula direto pro ponto certo.
const JUMP: i64 = from_ms(150);

/// Longe assim do ideal, começa a corrigir a velocidade...
const TOLERANCE: f32 = from_ms(10) as f32;
/// ...e para quando chega perto assim.
const SETTLED: f32 = from_ms(2) as f32;
/// Em quantos quadros a correção desfaz a diferença, enquanto não bate no limite.
const CORRECT_OVER: f32 = 5.0 * RATE as f32;

/// Abaixo disto (−50 dB), é silêncio: dá pra encurtar ou esticar sem ninguém ouvir.
const QUIET: f32 = 1e-5;

/// Encurtar a voz tira dela um período do tom (de 2,5 a 10 ms) e emenda nestes 5 ms. Só
/// vale se os dois lados forem mesmo parecidos, e no máximo uma vez a cada 3 pacotes.
const PERIODS: std::ops::RangeInclusive<usize> = 120..=480;
const JOIN: usize = 240;
const ALIKE: f32 = 0.9;
const REST: u32 = 3;

/// Todo corte é emendado neste tanto de quadros.
const SPLICE: u32 = 128;

/// Uma hora tão longe da esperada não é atraso: quem fala recomeçou.
const FAR: i64 = from_ms(2_000);
/// Tantos pacotes seguidos no passado também são um recomeço.
const RESTART: u32 = 10;

/// Um pacote com a hora em que chegou.
pub(crate) struct Parcel {
    arrived: i64,
    seq: u32,
    time: i64,
    last: bool,
    len: usize,
    data: [u8; MAX_PACKET],
}

impl Parcel {
    /// `now` e a hora do pacote são em microssegundos. `None` se passa do tamanho.
    pub fn new(now: u64, packet: &crate::codec::Packet) -> Option<Self> {
        let mut data = [0; MAX_PACKET];
        data.get_mut(..packet.data.len())?
            .copy_from_slice(packet.data);
        Some(Self {
            arrived: frames(now),
            seq: packet.seq,
            time: frames(packet.time),
            last: packet.last,
            len: packet.data.len(),
            data,
        })
    }

    fn bytes(&self) -> &[u8] {
        &self.data[..self.len]
    }
}

/// O que a fila já viveu. Os atrasos são em milissegundos.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub received: u32,
    /// Pacotes que faltaram e foram inventados.
    pub hidden: u32,
    /// Chegaram depois da hora de tocar.
    pub late: u32,
    /// Jogados fora pra não ficar pra trás.
    pub skipped: u32,
    /// Não deu pra descomprimir.
    pub damaged: u32,
    /// Quanto a fila atrasa o som agora, além da rede.
    pub delay: u32,
    /// Quanto ela quer atrasar.
    pub target: u32,
}

/// Quanto cada tipo de som pode esperar na fila, e quanto a velocidade pode mudar.
struct Limits {
    least: i64,
    most: i64,
    speed: f32,
}

const fn limits(kind: Kind) -> Limits {
    match kind {
        Kind::Voice => Limits {
            least: from_ms(30),
            most: from_ms(300),
            speed: 0.005,
        },
        // Música acusa mais a mudança, e a imagem não pode ficar na frente do som.
        Kind::Screen => Limits {
            least: from_ms(60),
            most: from_ms(250),
            speed: 0.003,
        },
    }
}

/// Quanto os pacotes atrasam além do mais rápido deles.
struct Jitter {
    /// Que parte dos pacotes atrasou cada tanto, de 5 em 5 ms. Os velhos vão sumindo.
    shares: [f32; Self::BUCKETS],
    seen: u32,
    /// O menor "chegada menos captura" das duas últimas janelas: o pacote mais rápido.
    fastest: i64,
    fastest_before: i64,
    in_window: u32,
    last_arrival: i64,
}

impl Jitter {
    const BUCKETS: usize = 100;
    const WIDTH: i64 = from_ms(5);
    /// Uns 5 s de pacotes por janela.
    const WINDOW: u32 = 250;
    /// Cada pacote novo pesa isto: a memória é de uns 10 s.
    const WEIGHT: f32 = 0.002;
    /// Que parte dos pacotes tem que chegar a tempo.
    const ON_TIME: f32 = 0.97;
    /// Folga pro som ser pedido aos trancos, de 10 em 10 ms.
    const MARGIN: i64 = from_ms(15);
    /// Antes de conhecer a rede, espera pelo menos isto.
    const UNKNOWN: i64 = from_ms(60);

    fn new() -> Self {
        Self {
            shares: [0.0; Self::BUCKETS],
            seen: 0,
            fastest: i64::MAX,
            fastest_before: i64::MAX,
            in_window: 0,
            last_arrival: 0,
        }
    }

    fn base(&self) -> i64 {
        self.fastest.min(self.fastest_before)
    }

    /// Esquece o mais rápido, mas não o jeito da rede.
    fn forget_base(&mut self) {
        self.fastest = i64::MAX;
        self.fastest_before = i64::MAX;
        self.in_window = 0;
    }

    fn arrived(&mut self, parcel: &Parcel) {
        let transit = parcel.arrived - parcel.time;
        // Numa pausa longa os relógios se afastaram; e com outra hora, a conta é outra.
        let idle = parcel.arrived - self.last_arrival > from_ms(5_000);
        if idle || (self.base() != i64::MAX && (transit - self.base()).abs() > FAR) {
            self.forget_base();
        }
        self.last_arrival = parcel.arrived;
        if self.in_window == Self::WINDOW {
            self.fastest_before = self.fastest;
            self.fastest = i64::MAX;
            self.in_window = 0;
        }
        self.in_window += 1;
        self.fastest = self.fastest.min(transit);
        let late = ((transit - self.base()) / Self::WIDTH) as usize;
        self.seen = self.seen.saturating_add(1);
        let weight = Self::WEIGHT.max(1.0 / self.seen as f32);
        self.shares.iter_mut().for_each(|s| *s *= 1.0 - weight);
        self.shares[late.min(Self::BUCKETS - 1)] += weight;
    }

    fn target(&self, limits: &Limits) -> i64 {
        let mut sum = 0.0;
        let enough = self
            .shares
            .iter()
            .position(|share| {
                sum += share;
                sum >= Self::ON_TIME
            })
            .unwrap_or(Self::BUCKETS - 1);
        let mut target = (enough as i64 + 1) * Self::WIDTH + Self::MARGIN;
        if self.seen < 25 {
            target = target.max(Self::UNKNOWN);
        }
        target.clamp(limits.least, limits.most)
    }
}

enum State {
    /// Sem nada pra tocar, ou juntando o começo. Conta quanto já esperou.
    Waiting(i64),
    Playing,
}

pub(crate) struct Queue {
    limits: Limits,
    channels: usize,
    decoder: Box<dyn Decoder>,
    slots: Box<[Option<Parcel>]>,
    state: State,
    jitter: Jitter,
    stats: Stats,

    /// A hora do próximo som a descomprimir. `None` até o primeiro pacote tocar.
    next: Option<i64>,
    /// O número do último pacote que tocou.
    played: u32,
    /// Pacotes inventados em seguida.
    run: u32,
    /// Desses, quantos sem saber se era perda ou só demora.
    stalled: i64,
    /// Pacotes seguidos que vieram do passado, e o número do último.
    behind: u32,
    behind_seq: u32,

    /// Pacotes desde a última vez que a voz foi encurtada.
    since_cut: u32,

    /// Os 20 ms que acabaram de ser descomprimidos.
    scratch: Box<[f32]>,
    /// O que já dá pra tocar, com os canais intercalados.
    ready: Box<[f32]>,
    read: usize,
    written: usize,
    /// O que vem agora não continua o anterior: a emenda parte de onde ele parou, em
    /// `held`, sem passar da altura dos dois.
    jumped: bool,
    splice: u32,
    held: [f32; 2],

    /// Quanto a fila atrasa o som, em média.
    delay: f32,
    correcting: bool,
    /// Quanto anda por quadro tocado. Exatamente 1 deixa o som intacto.
    speed: f32,
    /// O pedaço de quadro que já andou, de 0 a 1.
    part: f32,
}

impl Queue {
    pub fn new(kind: Kind, decoder: Box<dyn Decoder>) -> Self {
        let channels = kind.channels();
        Self {
            limits: limits(kind),
            channels,
            decoder,
            slots: (0..SLOTS).map(|_| None).collect(),
            state: State::Waiting(0),
            jitter: Jitter::new(),
            stats: Stats::default(),
            next: None,
            played: 0,
            run: 0,
            stalled: 0,
            behind: 0,
            behind_seq: 0,
            since_cut: 0,
            scratch: vec![0.0; PACKET * channels].into(),
            ready: vec![0.0; SIZE * channels].into(),
            read: 0,
            written: 0,
            jumped: false,
            splice: 0,
            held: [0.0; 2],
            delay: 0.0,
            correcting: false,
            speed: 1.0,
            part: 0.0,
        }
    }

    pub fn stats(&self) -> Stats {
        let ms = |frames: i64| (frames.max(0) * 1_000 / i64::from(RATE)) as u32;
        Stats {
            delay: match self.state {
                State::Playing => ms(self.delay as i64),
                State::Waiting(_) => 0,
            },
            target: ms(self.target()),
            ..self.stats
        }
    }

    fn target(&self) -> i64 {
        self.jitter.target(&self.limits)
    }

    /// Guarda um pacote que chegou.
    pub fn push(&mut self, parcel: Parcel) {
        self.stats.received = self.stats.received.wrapping_add(1);
        if self.waiting().any(|p| p.time == parcel.time) {
            return;
        }
        // Meio pacote de folga: as horas não caem certinho de 20 em 20 ms.
        if let Some(next) = self.next.filter(|next| parcel.time < next - STEP / 2) {
            let follows = self.behind > 0 && parcel.seq == self.behind_seq.wrapping_add(1);
            self.behind = if follows { self.behind + 1 } else { 1 };
            self.behind_seq = parcel.seq;
            let far = next - parcel.time > FAR;
            if self.behind < if far { 2 } else { RESTART } {
                self.stats.late = self.stats.late.wrapping_add(1);
                if !far {
                    self.jitter.arrived(&parcel);
                }
                return;
            }
            self.start_over();
        }
        self.behind = 0;
        self.jitter.arrived(&parcel);
        if self.slots.iter().all(Option::is_some) {
            if let Some(oldest) = self.oldest() {
                self.slots[oldest] = None;
                self.stats.skipped = self.stats.skipped.wrapping_add(1);
            }
        }
        if let Some(free) = self.slots.iter_mut().find(|slot| slot.is_none()) {
            *free = Some(parcel);
        }
    }

    /// Enche `out` com um número inteiro de quadros. Sem nada pra tocar, sai silêncio.
    pub fn pull(&mut self, now: u64, out: &mut [f32]) {
        let now = frames(now);
        if let State::Playing = self.state {
            let weight = (out.len() / self.channels) as f32 / RATE as f32;
            self.delay += (self.delay_at(now) as f32 - self.delay) * weight.min(1.0);
            self.follow_clock();
        }
        for frame in out.chunks_exact_mut(self.channels) {
            // No meio de dois quadros, a curva precisa também dos dois seguintes.
            while self.written - self.read < 4 {
                self.fill(now);
            }
            for (channel, sample) in frame.iter_mut().enumerate() {
                *sample = self.sample(channel);
            }
            self.advance();
        }
    }

    fn waiting(&self) -> impl Iterator<Item = &Parcel> {
        self.slots.iter().flatten()
    }

    /// Onde está o pacote mais velho.
    fn oldest(&self) -> Option<usize> {
        let time = |i: &usize| self.slots[*i].as_ref().map_or(i64::MAX, |p| p.time);
        (0..self.slots.len())
            .filter(|i| self.slots[*i].is_some())
            .min_by_key(time)
    }

    /// Quem fala recomeçou: nada do que havia vale.
    fn start_over(&mut self) {
        self.slots.iter_mut().for_each(|slot| *slot = None);
        self.jitter.forget_base();
        self.decoder.reset();
        self.next = None;
        self.wait();
    }

    fn wait(&mut self) {
        self.state = State::Waiting(0);
        self.run = 0;
        self.stalled = 0;
        self.jumped = true;
    }

    /// Quanto o som que toca agora está atrás do pacote mais rápido.
    fn delay_at(&self, now: i64) -> i64 {
        let playing = self.next.unwrap_or(0) - (self.written - self.read) as i64;
        now - playing - self.jitter.base()
    }

    /// Põe mais som em `ready`, ou tira um pacote da fila.
    fn fill(&mut self, now: i64) {
        match self.state {
            State::Waiting(waited) => self.fill_waiting(now, waited),
            State::Playing => self.fill_playing(),
        }
    }

    fn fill_waiting(&mut self, now: i64, waited: i64) {
        let times = |q: &Self| {
            let first = q.waiting().map(|p| p.time).min()?;
            Some((first, q.waiting().map(|p| p.time).max()?))
        };
        let Some((first, newest)) = times(self) else {
            self.state = State::Waiting(0);
            self.write_silence(BLOCK);
            return;
        };
        let target = self.target();
        if waited < target && newest + STEP - first < target {
            self.state = State::Waiting(waited + BLOCK as i64);
            self.write_silence(BLOCK);
            return;
        }
        // Chegou muita coisa junta: começa perto do fim, e não do começo.
        let behind = now - first - self.jitter.base() - target;
        let skip = (behind / STEP * STEP).min(newest - first).max(0);
        self.next = Some(first + skip);
        self.drop_before(first + skip);
        self.state = State::Playing;
        self.run = 0;
        self.stalled = 0;
        self.jumped = true;
        self.delay = self.delay_at(now) as f32;
        self.correcting = false;
    }

    fn fill_playing(&mut self) {
        self.catch_up();
        let next = self.next.unwrap_or(0);
        let Some(oldest) = self.oldest() else {
            // Pode ser perda ou demora. Sem andar a hora, uma demora vira espera maior.
            self.stalled += 1;
            self.hide(None);
            return;
        };
        let (seq, time) = match &self.slots[oldest] {
            Some(parcel) => (parcel.seq, parcel.time),
            None => return,
        };
        // Se era perda, o que foi inventado enquanto a fila estava vazia já conta.
        let already = (self.stalled * STEP).min(time - next).max(0);
        self.stalled = 0;
        let next = next + already;
        self.next = Some(next);
        let gap = time - next;
        if gap > MAX_GAP {
            self.wait();
            return;
        }
        if gap > STEP / 2 {
            self.next = Some(next + STEP.min(gap));
            if seq == self.played.wrapping_add(1) {
                // Nada se perdeu: quem fala fez uma pausa.
                self.jumped = true;
                self.write_silence(STEP.min(gap) as usize);
            } else {
                self.hide((gap < STEP * 3 / 2).then_some(oldest));
            }
            return;
        }
        let Some(parcel) = self.slots[oldest].take() else {
            return;
        };
        self.play(&parcel);
    }

    fn play(&mut self, parcel: &Parcel) {
        self.played = parcel.seq;
        self.next = Some(parcel.time + STEP);
        if self
            .decoder
            .decode(parcel.bytes(), &mut self.scratch)
            .is_err()
        {
            self.stats.damaged = self.stats.damaged.wrapping_add(1);
            self.hide(None);
            return;
        }
        // Do disfarce pra voz de verdade, sem estalo.
        self.jumped |= self.run > 0;
        self.run = 0;
        repair(&mut self.scratch);
        if parcel.last {
            self.write();
            self.wait();
            return;
        }
        let extra = self.delay - self.target() as f32;
        let quiet = power(&self.scratch) < QUIET;
        if quiet && extra > STEP as f32 && self.waiting().next().is_some() {
            self.delay -= STEP as f32;
            self.jumped = true;
        } else if quiet && extra < -STEP as f32 {
            self.delay += STEP as f32;
            self.write();
            self.jumped = true;
            self.write();
        } else if extra > STEP as f32 {
            self.shorten();
        } else {
            self.write();
        }
    }

    /// Toca este pacote sem um período do tom: mais curto, na mesma altura. Se a voz não se
    /// repete neste pedaço, toca inteiro e tenta no próximo.
    fn shorten(&mut self) {
        self.since_cut = self.since_cut.saturating_add(1);
        let period = (self.channels == 1 && self.since_cut >= REST)
            .then(|| period_of(&self.scratch))
            .flatten();
        let Some(period) = period else {
            self.write();
            return;
        };
        self.since_cut = 0;
        self.delay -= period as f32;
        for i in 0..PACKET - period {
            let new = (i as f32 / JOIN as f32).min(1.0);
            let sample = self.scratch[i] * (1.0 - new) + self.scratch[i + period] * new;
            self.write_frame([sample; 2]);
        }
    }

    /// Muito atrás do ideal: pula pro ponto certo.
    fn catch_up(&mut self) {
        let extra = self.delay as i64 - self.target();
        let (Some(next), Some(newest)) = (self.next, self.waiting().map(|p| p.time).max()) else {
            return;
        };
        let skip = (extra / STEP * STEP).min(newest - next);
        if extra < JUMP || skip < STEP {
            return;
        }
        self.next = Some(next + skip);
        self.drop_before(next + skip);
        self.delay -= skip as f32;
        self.stalled = 0;
        self.jumped = true;
    }

    fn drop_before(&mut self, time: i64) {
        for slot in &mut self.slots {
            if slot.as_ref().is_some_and(|p| p.time < time - STEP / 2) {
                *slot = None;
                self.stats.skipped = self.stats.skipped.wrapping_add(1);
            }
        }
    }

    /// Inventa 20 ms. `next` é onde está o pacote seguinte, se já chegou.
    fn hide(&mut self, next: Option<usize>) {
        if self.run >= MAX_HIDDEN {
            self.wait();
            return;
        }
        self.run += 1;
        self.stats.hidden = self.stats.hidden.wrapping_add(1);
        let next = next.and_then(|i| self.slots[i].as_ref()).map(Parcel::bytes);
        if self.decoder.conceal(next, &mut self.scratch).is_err() {
            self.scratch.fill(0.0);
            self.jumped = true;
        }
        repair(&mut self.scratch);
        if self.run > HIDDEN_LOUD {
            let share = |run: u32| (MAX_HIDDEN - run) as f32 / (MAX_HIDDEN - HIDDEN_LOUD) as f32;
            let (from, to) = (share(self.run - 1), share(self.run));
            crate::level::ramp(&mut self.scratch, self.channels, from, to, PACKET);
        }
        self.write();
    }

    fn write_silence(&mut self, frames: usize) {
        for _ in 0..frames {
            self.write_frame([0.0; 2]);
        }
    }

    /// Passa o que está em `scratch` pra `ready`.
    fn write(&mut self) {
        for i in 0..PACKET {
            let at = i * self.channels;
            let right = self.scratch[at + self.channels - 1];
            self.write_frame([self.scratch[at], right]);
        }
    }

    fn write_frame(&mut self, mut frame: [f32; 2]) {
        if self.jumped {
            self.jumped = false;
            self.splice = SPLICE;
            let last = self.at(self.written.wrapping_sub(1));
            self.held[..self.channels].copy_from_slice(&self.ready[last..last + self.channels]);
        }
        if self.splice > 0 {
            let left = self.splice as f32 / SPLICE as f32;
            for (new, held) in frame.iter_mut().zip(self.held) {
                *new += (held - *new) * left;
            }
            self.splice -= 1;
        }
        let at = self.at(self.written);
        self.ready[at..at + self.channels].copy_from_slice(&frame[..self.channels]);
        self.written = self.written.wrapping_add(1);
    }

    /// Onde fica um quadro em `ready`.
    fn at(&self, frame: usize) -> usize {
        (frame & (SIZE - 1)) * self.channels
    }

    fn sample(&self, channel: usize) -> f32 {
        let get = |offset: usize| self.ready[self.at(self.read.wrapping_add(offset)) + channel];
        if self.part == 0.0 {
            return get(0);
        }
        // Uma curva que passa pelos vizinhos (Catmull-Rom).
        let (a, b, c, d, t) = (get(usize::MAX), get(0), get(1), get(2), self.part);
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    }

    fn advance(&mut self) {
        self.read = self.read.wrapping_add(1);
        self.part += self.speed - 1.0;
        if (0.0..1.0).contains(&self.part) {
            return;
        }
        let whole = if self.part >= 1.0 { 1 } else { usize::MAX };
        if self.correcting {
            self.read = self.read.wrapping_add(whole);
            self.part = (self.part - self.part.floor()).min(0.999_999);
        } else {
            // A correção acabou em cima de um quadro: volta ao som intacto.
            if self.part >= 1.0 {
                self.read = self.read.wrapping_add(1);
            }
            self.part = 0.0;
            self.speed = 1.0;
        }
    }

    /// Fila maior que o ideal é a rede melhorando ou o outro PC mais rápido: toca um tico
    /// mais rápido, até acertar. Menor, mais devagar.
    fn follow_clock(&mut self) {
        let extra = self.delay - self.target() as f32;
        if extra.abs() > TOLERANCE {
            self.correcting = true;
        } else if extra.abs() < SETTLED {
            self.correcting = false;
        }
        if self.correcting {
            let limit = self.limits.speed;
            self.speed = 1.0 + (extra / CORRECT_OVER).clamp(-limit, limit);
        } else if self.part == 0.0 {
            self.speed = 1.0;
        }
    }
}

/// De quanto em quanto o começo deste som se repete, se ele se repete.
fn period_of(sound: &[f32]) -> Option<usize> {
    let start = &sound[..JOIN];
    let alike = |period: usize, every: usize| {
        let (mut both, mut a, mut b) = (0.0, 0.0, 0.0);
        let pairs = start.iter().zip(&sound[period..period + JOIN]);
        for (x, y) in pairs.step_by(every) {
            both += x * y;
            a += x * x;
            b += y * y;
        }
        both / (a * b).sqrt().max(1e-9)
    };
    let best = |range: std::ops::RangeInclusive<usize>, by: usize, every: usize| {
        range
            .step_by(by)
            .map(|period| (period, alike(period, every)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    };
    // Primeiro por alto, depois em volta do melhor.
    let (near, _) = best(PERIODS, 4, 4)?;
    let around = near.saturating_sub(4).max(*PERIODS.start())..=(near + 4).min(*PERIODS.end());
    let (period, alike) = best(around, 1, 1)?;
    (alike > ALIKE).then_some(period)
}

#[cfg(test)]
mod tests;
