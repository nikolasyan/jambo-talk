//! Quanto mandar pra cada pessoa (`docs/rust-total.md`, "Quanto mandar" e "Contrato da junção").
//!
//! Cada fonte tem no máximo duas compressões: a boa, na qualidade escolhida, e a leve. Cada
//! pessoa recebe uma delas ou nada. Quando não cabe, o corte segue sempre a mesma ordem: tela
//! na leve, câmera na leve, câmera parada, tela parada. A voz nunca é cortada.
//!
//! Cada pessoa tem um limite, que começa só com a voz. Com a fila medida e boa, ela recebe a
//! versão leve na taxa mais baixa: só então, com imagem passando, o `jambo-core` mede a banda, e o limite cresce um pouco por segundo enquanto não
//! houver fila nem perda. É assim que se descobre quanto cabe: a banda medida só cresce até
//! mais ou menos o dobro do que está sendo usado, então ficar abaixo dela sem experimentar
//! prenderia a imagem na leve pra sempre.
//!
//! Deu fila, desce na hora. Se foi logo depois de subir, aquele é o teto por um tempo, que
//! dobra a cada vez: assim não fica trocando sem parar. Várias pessoas saem pela mesma
//! internet, e a fila dela aparece em todas: todas descem juntas. A internet fraca de um só
//! aparece só nele, e não piora a imagem dos outros.
//!
//! Os números foram acertados com a conta de banda do `jambo-core` numa internet simulada
//! (`tests/banda.rs`). Falta medir com internet de verdade.

use std::{collections::BTreeMap, time::Duration};

use crate::io::{Encoding, Level, Measure, PeerId, Sends, Video};

/// A voz com as sobras da rede, em bits por segundo.
const VOICE: u64 = 50_000;
/// O som da tela, estéreo.
const SCREEN_SOUND: u64 = 140_000;

/// Fila até onde o caminho está livre, a que pede pra descer e a que já atrasa a voz.
const FREE_MS: f32 = 15.0;
const BUSY_MS: f32 = 40.0;
const VERY_BUSY_MS: f32 = 100.0;
/// Perda a partir da qual a ligação está sobrecarregada.
const LOSS: f32 = 0.1;

/// Quanto tempo de voz boa antes da primeira imagem, e antes de voltar a subir.
const GOOD_VOICE: Duration = Duration::from_millis(1_500);
/// Depois de um corte leve, tempo pra ele fazer efeito antes do próximo.
const SETTLE: Duration = Duration::from_secs(2);
/// Um passo por segundo, de 13%: passando do que cabe, a voz atrasa pouco e por pouco tempo.
const STEP: Duration = Duration::from_secs(1);
const GROW: f64 = 1.13;
/// Voltando de um engasgo, até 70% do que já cabia, não há o que descobrir: sobe mais rápido.
const REGROW: f64 = 1.25;
const KNOWN: f64 = 0.7;
/// Dar fila antes disto depois de subir é sinal de que não cabia.
const TOO_SOON: Duration = Duration::from_secs(30);
/// Por quanto tempo vale o teto descoberto assim, e o máximo que esse tempo cresce.
const CALM: Duration = Duration::from_secs(10);
const MAX_CALM: Duration = Duration::from_secs(240);
/// O teto da soma vale mais: experimentar ali atrasa a voz de todo mundo.
const ROOM_CALM: Duration = Duration::from_secs(30);
/// Esperando na leve por uma boa que já está alta demais pra subir aos poucos.
const STUCK: Duration = Duration::from_secs(5);

/// A versão leve da câmera e da tela.
const LIGHT_CAM: Encoding = Encoding {
    width: 854,
    height: 480,
    fps: 15,
    bitrate: 350_000,
};
const LIGHT_SCREEN: Encoding = Encoding {
    width: 854,
    height: 480,
    fps: 10,
    bitrate: 600_000,
};

/// A versão leve de uma boa. Nunca passa dela.
pub(crate) fn light_of(kind: Video, good: Encoding) -> Encoding {
    let light = match kind {
        Video::Cam => LIGHT_CAM,
        Video::Screen => LIGHT_SCREEN,
    };
    Encoding {
        width: light.width.min(good.width),
        height: light.height.min(good.height),
        fps: light.fps.min(good.fps),
        bitrate: light.bitrate.min(good.bitrate),
    }
}

/// A menor e a maior taxa de uma versão.
fn range(kind: Video, good: Encoding, level: Level) -> (u64, u64) {
    let light = u64::from(light_of(kind, good).bitrate);
    let full = u64::from(good.bitrate);
    match level {
        Level::Off => (0, 0),
        Level::Good if light_of(kind, good) != good => ((full / 4).max(light), full),
        _ => (light / 4, light),
    }
}

/// Quantos degraus foram cortados, na ordem do combinado. 0 é tudo na boa.
type Cut = u8;
const LIGHT_BOTH: Cut = 2;
const ALL: Cut = 4;

/// O que esta pessoa quer do que você tem ligado, com a compressão boa de cada um.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Ask {
    pub cam: Option<Encoding>,
    pub screen: Option<Encoding>,
    pub screen_sound: bool,
    /// Vai pelo servidor do meio do caminho: só a leve.
    pub relayed: bool,
}

/// Quanto cada imagem pode gastar.
type Rates = BTreeMap<(Video, Level), u64>;

impl Ask {
    fn floor(&self) -> Cut {
        if self.relayed {
            LIGHT_BOTH
        } else {
            0
        }
    }

    pub(crate) fn sends(&self, cut: Cut) -> Sends {
        let level = |kind, good: Option<Encoding>, light: Cut, off: Cut| match good {
            Some(good) if cut < off => {
                // Se a escolhida já é leve, é uma compressão só.
                let same = light_of(kind, good) == good;
                if cut < light || same {
                    Level::Good
                } else {
                    Level::Light
                }
            }
            _ => Level::Off,
        };
        let screen = level(Video::Screen, self.screen, 1, 4);
        Sends {
            cam: level(Video::Cam, self.cam, 2, 3),
            screen,
            screen_sound: self.screen_sound && screen != Level::Off,
        }
    }

    /// O que esse corte manda, cada um com a menor e a maior taxa.
    fn videos(&self, cut: Cut) -> impl Iterator<Item = (Video, Level, (u64, u64))> {
        let sends = self.sends(cut);
        [
            (Video::Cam, self.cam, sends.cam),
            (Video::Screen, self.screen, sends.screen),
        ]
        .into_iter()
        .filter_map(|(kind, good, level)| Some((kind, level, range(kind, good?, level))))
        .filter(|(_, level, _)| *level != Level::Off)
    }

    /// O que esse corte gasta fora as imagens.
    fn sound(&self, cut: Cut) -> u64 {
        let screen = self.sends(cut).screen_sound;
        VOICE + if screen { SCREEN_SOUND } else { 0 }
    }

    fn full(&self, cut: Cut) -> u64 {
        self.sound(cut) + self.videos(cut).map(|(.., (_, full))| full).sum::<u64>()
    }

    /// Com o último a subir na menor taxa. É o que falta pra passar do degrau de baixo.
    fn least(&self, cut: Cut) -> u64 {
        let last = self.last(cut);
        let videos = self.videos(cut);
        let one = |(kind, _, (least, full))| if Some(kind) == last { least } else { full };
        self.sound(cut) + videos.map(one).sum::<u64>()
    }

    /// Qual imagem entrou ou melhorou por último nesse degrau.
    fn last(&self, cut: Cut) -> Option<Video> {
        let first = if cut == 0 || cut == 3 {
            [
                self.screen.map(|_| Video::Screen),
                self.cam.map(|_| Video::Cam),
            ]
        } else {
            [
                self.cam.map(|_| Video::Cam),
                self.screen.map(|_| Video::Screen),
            ]
        };
        first.into_iter().flatten().next()
    }

    /// O degrau que cabe nesse limite, e a taxa de cada imagem.
    fn fit(&self, bps: f64) -> (Cut, Rates) {
        let bps = bps as u64;
        let mut cuts = self.floor()..ALL;
        let cut = cuts.find(|c| self.least(*c) <= bps).unwrap_or(ALL);
        let last = self.last(cut);
        let spare = bps.saturating_sub(self.least(cut));
        let one = |(kind, level, (least, full)): (Video, Level, (u64, u64))| {
            let rate = if Some(kind) == last {
                (least + spare).min(full)
            } else {
                full
            };
            ((kind, level), rate)
        };
        (cut, self.videos(cut).map(one).collect())
    }

    fn cost(&self, cut: Cut, rates: &Rates) -> u64 {
        let rate = |(kind, level, _)| rates.get(&(kind, level)).copied().unwrap_or(0);
        self.sound(cut) + self.videos(cut).map(rate).sum::<u64>()
    }
}

/// Por que alguém recebe menos do que pediu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CutReason {
    /// A ligação passa pelo servidor do meio do caminho.
    Relay,
    /// A internet não aguenta.
    Internet,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Plan {
    pub sends: Sends,
    pub cut: Option<CutReason>,
}

/// O limite de uma pessoa.
#[derive(Debug)]
struct Pace {
    /// Quanto dá pra gastar com ela, contando a voz.
    bps: f64,
    /// O que está sendo gasto.
    cost: u64,
    /// A última medida já contada.
    seen: Option<Duration>,
    /// Desde quando não há fila nem perda.
    good: Option<Duration>,
    /// Quando o gasto subiu e quando o limite desceu pela última vez.
    raised: Option<Duration>,
    grew: Option<Duration>,
    fell: Option<Duration>,
    /// Quando houve fila ou perda pela última vez.
    bad: Option<Duration>,
    /// O gasto que não coube, e até quando não passar dele.
    ceiling: Option<(f64, Duration)>,
    calm: Duration,
    /// O gasto que vinha cabendo antes de a internet piorar.
    held: f64,
    /// Já não coube: não puxa a taxa dos outros pra baixo quando tenta de novo.
    weak: bool,
    /// Quanto falta gastar pra receber a boa que os outros recebem, e desde quando.
    stuck: Option<(u64, Duration)>,
}

impl Pace {
    fn new() -> Self {
        Self {
            bps: VOICE as f64,
            cost: VOICE,
            seen: None,
            good: None,
            raised: None,
            grew: None,
            fell: None,
            bad: None,
            ceiling: None,
            calm: CALM,
            held: 0.0,
            weak: false,
            stuck: None,
        }
    }

    /// Conta uma medida nova.
    fn step(&mut self, ask: &Ask, m: &Measure, room: &mut Room, now: Duration) {
        self.seen = Some(now);
        // A voz sozinha já mede a fila. Sem isso não se sabe nada: não começa nem muda.
        let Some(queue) = m.queue_ms else {
            self.good = None;
            return;
        };
        let first = ask.least(if ask.screen.is_some() { 3 } else { LIGHT_BOTH });
        let recent = |at: Option<Duration>, time| at.is_some_and(|at| now < at + time);
        if queue >= BUSY_MS || m.loss.is_some_and(|loss| loss >= LOSS) {
            self.good = None;
            let very = queue >= VERY_BUSY_MS;
            self.bad = Some(now);
            if very || !recent(self.fell, SETTLE) {
                self.fall(if very { 0.5 } else { 0.8 }, now);
            }
            return;
        }
        // O `jambo-core` solta o vídeo no ritmo da banda: acima dela não há fila no caminho, mas
        // a imagem espera aqui até ser jogada fora.
        let band = m.up_bps.map(|bps| bps as f64);
        if let Some(band) = band.filter(|band| self.cost > first && *band < self.cost as f64 * 0.8)
        {
            self.good = None;
            self.fall(band * 0.8 / self.cost as f64, now);
            return;
        }
        if queue > FREE_MS {
            self.good = None;
            return;
        }
        let good = *self.good.get_or_insert(now);
        if now < good + GOOD_VOICE {
            return;
        }
        let top = ask.full(ask.floor());
        if self.cost >= top && !recent(self.raised, TOO_SOON) {
            (self.weak, self.calm) = (false, CALM);
        }
        self.ceiling = self.ceiling.filter(|(_, until)| now < *until);
        if first == VOICE {
            self.bps = VOICE as f64; // Nada pra mandar: da próxima vez começa de baixo.
            return;
        }
        if self.bps < first as f64 {
            // A primeira imagem de cada pessoa é um salto: uma de cada vez.
            // A banda só é medida com imagem passando: sem ela, começa na taxa mais baixa.
            let known = band.map_or(0.0, |band| (first as f64 * 1.4).min(band * 0.4));
            let start = known.max(first as f64);
            let fits = self.ceiling.is_none_or(|(c, _)| c >= start);
            let turn = !recent(room.started, STEP);
            if fits && turn && room.take(start - self.cost as f64, now) {
                (self.bps, self.grew, room.started) = (start, Some(now), Some(now));
            }
            return;
        }
        let Some(band) = band.filter(|_| !recent(self.grew, STEP)) else {
            return;
        };
        // Entre um degrau e outro pode haver um salto: só o que falta pra ele.
        let cuts = (ask.floor()..ALL).map(|cut| ask.least(cut));
        let above = cuts.filter(|least| *least > self.cost).min();
        let grow = if self.bps < self.held * KNOWN {
            REGROW
        } else {
            GROW
        };
        let reach = (self.cost as f64 * grow).max(above.unwrap_or(0) as f64);
        let mut next = (self.bps * grow).min(band * 1.1).min(reach);
        if let Some((need, since)) = self.stuck {
            // A banda medida já cresceu o que dava com a leve, e a boa está logo ali.
            if now >= since + STUCK && band >= self.cost as f64 * 1.7 {
                next = next.max(need as f64);
            }
        }
        if let Some((ceiling, _)) = self.ceiling {
            next = next.min(ceiling);
        }
        next = next.min(top as f64);
        // Cada troca de taxa pode custar um quadro-chave: as pequenas não valem.
        let worth = next >= self.bps * 1.1 || next >= reach.min(top as f64);
        if worth && next > self.bps && room.take(next - self.bps, now) {
            (self.bps, self.grew) = (next, Some(now));
        }
        self.bps = self.bps.min(top as f64);
    }

    fn fall(&mut self, by: f64, now: Duration) {
        let cost = self.cost as f64;
        if self.raised.take().is_some_and(|at| now < at + TOO_SOON) {
            self.ceiling = Some((cost * 0.8, now + self.calm));
            self.calm = (self.calm * 2).min(MAX_CALM);
            self.weak = true;
            self.held = 0.0;
        } else {
            self.held = self.held.max(cost);
        }
        self.bps = (self.bps.min(cost) * by).max(VOICE as f64);
        self.fell = Some(now);
    }
}

/// O que cada pessoa quer, a última medida dela e quando ela chegou.
pub(crate) type Asks = BTreeMap<PeerId, (Ask, Measure, Option<Duration>)>;

/// O limite da soma: todas as ligações saem pela mesma internet.
#[derive(Debug)]
struct Room {
    total: f64,
    /// Quando alguém recebeu a primeira imagem, e quando a soma subiu, pela última vez.
    started: Option<Duration>,
    raised: Option<Duration>,
    fell: Option<Duration>,
    ceiling: Option<(f64, Duration)>,
    calm: Duration,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            total: 0.0,
            started: None,
            raised: None,
            fell: None,
            ceiling: None,
            calm: ROOM_CALM,
        }
    }
}

impl Room {
    /// Cabe gastar mais isto?
    fn take(&mut self, more: f64, now: Duration) -> bool {
        self.ceiling = self.ceiling.filter(|(_, until)| now < *until);
        if self
            .ceiling
            .is_some_and(|(most, _)| self.total + more > most)
        {
            return false;
        }
        self.total += more;
        self.raised = Some(now);
        true
    }

    /// Várias ligações ruins ao mesmo tempo: é a internet deste PC.
    fn check(&mut self, bad: usize, people: usize, now: Duration) {
        let recent = |at: Option<Duration>, time| at.is_some_and(|at| now < at + time);
        if bad < 2 || bad * 2 < people || recent(self.fell, SETTLE) {
            return;
        }
        self.fell = Some(now);
        if recent(self.raised.take(), TOO_SOON) {
            self.ceiling = Some((self.total * 0.8, now + self.calm));
            self.calm = (self.calm * 2).min(MAX_CALM);
        } else {
            self.calm = ROOM_CALM;
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Budget {
    people: BTreeMap<PeerId, Pace>,
    /// A taxa de cada compressão ligada.
    rates: Rates,
    room: Room,
}

impl Budget {
    pub fn plan(&mut self, asks: &Asks, now: Duration) -> BTreeMap<PeerId, Plan> {
        self.people.retain(|id, _| asks.contains_key(id));
        self.room.total = self.people.values().map(|pace| pace.cost as f64).sum();
        let total = self.room.total;
        for (id, (ask, m, at)) in asks {
            let pace = self.people.entry(id.clone()).or_insert_with(Pace::new);
            if let Some(at) = at.filter(|at| pace.seen != Some(*at)) {
                pace.step(ask, m, &mut self.room, at);
            }
        }
        self.room.total = total;
        let bad = |pace: &&Pace| pace.bad.is_some_and(|at| now < at + STEP);
        let bad = self.people.values().filter(bad).count();
        self.room.check(bad, asks.len(), now);

        let mut fits: BTreeMap<&PeerId, (Cut, Rates)> = BTreeMap::new();
        for (id, (ask, ..)) in asks {
            let bps = self.people.get(id).map_or(0.0, |pace| pace.bps);
            fits.insert(id, ask.fit(bps));
        }
        // A boa primeiro: quem não alcança a taxa dela cai pra leve.
        let mut rates = Rates::new();
        let mut stuck: BTreeMap<&PeerId, u64> = BTreeMap::new();
        for (level, kind) in [
            (Level::Good, Video::Screen),
            (Level::Good, Video::Cam),
            (Level::Light, Video::Screen),
            (Level::Light, Video::Cam),
        ] {
            let key = (kind, level);
            let Some(rate) = self.common(&fits, key) else {
                continue;
            };
            rates.insert(key, rate);
            for (id, (cut, wanted)) in &mut fits {
                let short = wanted.get(&key).is_some_and(|r| *r < rate - rate / 20);
                let Some((ask, ..)) = asks.get(*id).filter(|_| short) else {
                    continue;
                };
                if level == Level::Good {
                    wanted.insert(key, rate);
                    stuck.insert(id, ask.cost(*cut, wanted));
                }
                let below =
                    (*cut + 1..=ALL).find(|c| ask.videos(*c).all(|(k, l, _)| (k, l) != key));
                *cut = below.unwrap_or(ALL);
                *wanted = ask
                    .videos(*cut)
                    .map(|(k, l, (_, full))| ((k, l), full))
                    .collect();
            }
        }
        self.rates = rates;

        let mut plans = BTreeMap::new();
        for (id, (cut, _)) in &fits {
            let (Some((ask, ..)), Some(pace)) = (asks.get(*id), self.people.get_mut(*id)) else {
                continue;
            };
            let cost = ask.cost(*cut, &self.rates);
            if cost > pace.cost {
                pace.raised = Some(now);
            }
            pace.cost = cost;
            let since = pace.stuck.map_or(now, |(_, since)| since);
            pace.stuck = stuck.get(*id).map(|need| (*need, since));
            let less = cost < ask.full(0);
            let reason = if ask.relayed && cost >= ask.full(LIGHT_BOTH) {
                Some(CutReason::Relay)
            } else {
                // Subindo pela primeira vez não é problema: está só começando.
                pace.fell.is_some().then_some(CutReason::Internet)
            };
            let plan = Plan {
                sends: ask.sends(*cut),
                cut: reason.filter(|_| less),
            };
            plans.insert((*id).clone(), plan);
        }
        plans
    }

    /// A taxa de uma compressão, que é uma só pra todos que recebem ela: a menor entre os que
    /// estão subindo. Quem já não aguentou uma taxa dessas só conta se estiver perto.
    fn common(&self, fits: &BTreeMap<&PeerId, (Cut, Rates)>, key: (Video, Level)) -> Option<u64> {
        let wanted = fits.iter().filter_map(|(id, (_, rates))| {
            let weak = self.people.get(*id).is_some_and(|pace| pace.weak);
            rates.get(&key).map(|rate| (weak, *rate))
        });
        let wanted: Vec<_> = wanted.collect();
        let most = wanted.iter().map(|(_, rate)| *rate).max()?;
        let counts = wanted
            .into_iter()
            .filter(|(weak, rate)| !weak || *rate >= most * 7 / 10);
        counts.map(|(_, rate)| rate).min()
    }

    /// A compressão boa e a leve de uma fonte, na taxa de agora. `None`: ninguém recebe.
    pub fn encodings(&self, kind: Video, good: Encoding) -> (Option<Encoding>, Option<Encoding>) {
        let with = |level, encoding: Encoding| {
            let rate = self.rates.get(&(kind, level))?;
            let bitrate = u32::try_from(*rate).unwrap_or(u32::MAX);
            Some(Encoding {
                bitrate: bitrate.min(encoding.bitrate),
                ..encoding
            })
        };
        let light = light_of(kind, good);
        (with(Level::Good, good), with(Level::Light, light))
    }
}
