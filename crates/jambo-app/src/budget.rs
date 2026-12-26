//! Quanto mandar pra cada pessoa (`docs/rust-total.md`, "Quanto mandar" e "Contrato da junção").
//!
//! Cada fonte tem no máximo duas compressões: a boa, na qualidade escolhida, e a leve. Cada
//! pessoa recebe uma delas ou nada. Quando não cabe, o corte segue sempre a mesma ordem: tela
//! na leve, câmera na leve, câmera parada, tela parada. A voz nunca é cortada. Com as duas na
//! leve, a sobra é das duas: a câmera entra assim que cabe com a tela na taxa mais baixa.
//!
//! Cada pessoa tem um limite, que começa só com a voz. Com a fila medida e boa, ela recebe a
//! versão leve na taxa mais baixa: só então, com imagem passando, o `jambo-core` mede a banda,
//! e o limite cresce um pouco por segundo enquanto não houver fila nem perda. É assim que se descobre quanto cabe: a banda medida só cresce até
//! mais ou menos o dobro do que está sendo usado, então ficar abaixo dela sem experimentar
//! prenderia a imagem na leve pra sempre.
//!
//! Enquanto nada reclamou, sobe rápido: quem abre uma tela não espera 20 segundos pela imagem boa.
//! Quem segura a voz numa subida dessas é o `jambo-core`, que solta o vídeo no ritmo da banda.
//!
//! Quem chega depois não puxa a imagem dos outros pro fundo: entra na boa com o que já saía pra
//! todos dividido por igual, e daí sobem juntos. A soma não aumenta nessa hora.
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
/// Sem fila, perda nem queda há `CLEAN`, sobe assim.
const FAST: f64 = 1.5;
const CLEAN: Duration = Duration::from_secs(600);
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

/// Quem abre a tela com a câmera no ar segue com ela enquanto as duas não cabem, por até este
/// tempo. Depois vale a ordem do corte.
const HOLD: Duration = Duration::from_secs(5);
/// Um vídeo pedido e parado há tanto tempo precisa de um motivo. As primeiras imagens saem uma
/// pessoa por vez: no começo, cada pessoa a mais espera mais um pouco.
const STOPPED: Duration = Duration::from_secs(5);
const TURN: Duration = Duration::from_secs(1);

/// Com esta parte da taxa pra cima, a imagem segue no mesmo tamanho e quadros por segundo, só um
/// pouco menos nítida quando tudo se mexe.
const FINE: f64 = 0.5;
/// Uma internet boa chega na qualidade escolhida antes disto. Quem passa mais tempo recebendo bem
/// menos já não está começando: precisa de um motivo, mesmo que nada tenha piorado.
const START: Duration = Duration::from_secs(30);
/// Por quanto tempo essa conta espera quem caiu: cada volta recomeça de baixo.
const GONE: Duration = Duration::from_secs(60);
/// Sem pedir nada por este tempo, a pessoa parou de ver: quando pedir, é outro começo.
const IDLE: Duration = Duration::from_secs(5);

/// Com várias pessoas, quem já deu fila gastando até tantas vezes o mínimo das duas imagens só
/// volta a receber as duas com esta parte da subida de folga. Sem isso a voz espera mais.
const NEAR: f64 = 1.4;
const SLACK: f64 = 0.4;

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

    /// Com quem está subindo na menor taxa. É o que falta pra passar do degrau de baixo.
    fn least(&self, cut: Cut) -> u64 {
        let videos = self.videos(cut);
        let one = |(kind, _, (least, full))| if self.grows(cut, kind) { least } else { full };
        self.sound(cut) + videos.map(one).sum::<u64>()
    }

    /// O que o limite precisa ter pra passar pra esse degrau.
    fn need(&self, cut: Cut, careful: bool) -> f64 {
        let least = self.least(cut) as f64;
        if careful && cut == LIGHT_BOTH && self.cam.is_some() && self.screen.is_some() {
            least + (self.full(cut) as f64 - least) * SLACK
        } else {
            least
        }
    }

    /// Esta imagem fica com a sobra nesse degrau? Com as duas na leve, as duas sobem juntas.
    fn grows(&self, cut: Cut, kind: Video) -> bool {
        cut == LIGHT_BOTH || self.last(cut) == Some(kind)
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

    /// O degrau que cabe nesse limite, e a taxa de cada imagem. `careful`: só com folga.
    fn fit(&self, bps: f64, careful: bool) -> (Cut, Rates) {
        let mut cuts = self.floor()..ALL;
        // Dois degraus que mandam o mesmo são um só: vale o de baixo.
        let same = |c: Cut| self.sends(c) == self.sends(c + 1);
        let cut = cuts.find(|c| !same(*c) && self.need(*c, careful) <= bps);
        let cut = cut.unwrap_or(ALL);
        (cut, self.split(cut, bps))
    }

    /// A taxa de cada imagem nesse degrau, com a sobra dividida entre as que sobem.
    fn split(&self, cut: Cut, bps: f64) -> Rates {
        let room = |(kind, _, (least, full))| {
            if self.grows(cut, kind) {
                full - least
            } else {
                0
            }
        };
        let whole = self.videos(cut).map(room).sum::<u64>().max(1) as f64;
        let part = ((bps - self.least(cut) as f64) / whole).clamp(0.0, 1.0);
        let one = |video: (Video, Level, (u64, u64))| {
            let (kind, level, (_, full)) = video;
            let rate = full - (room(video) as f64 * (1.0 - part)) as u64;
            ((kind, level), rate)
        };
        self.videos(cut).map(one).collect()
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
    /// A internet não reclamou: é este limite que ainda não deixou.
    Held,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Plan {
    pub sends: Sends,
    pub cut: Option<CutReason>,
    /// Uma imagem que a pessoa quer está parada há uns segundos, pelo motivo de `cut`.
    pub stopped: bool,
    /// Quem recebe nota a diferença: a imagem parou, foi pra leve ou está com menos de metade da
    /// taxa. Pelo servidor do meio do caminho, a leve é o esperado e não conta.
    pub visible: bool,
}

impl Plan {
    /// Vai bem menos, mas ainda pode ser só o começo: não dá pra dizer que está ruim nem bom.
    pub fn starting(&self) -> bool {
        self.visible && self.cut.is_none()
    }
}

/// Há quanto tempo alguém recebe bem menos do que pediu, sem contar as quedas.
#[derive(Debug, Default)]
struct Low {
    time: Duration,
    at: Duration,
    /// Desde quando não pede vídeo nenhum. Quem volta de uma queda demora um instante pra dizer.
    idle: Option<Duration>,
}

impl Low {
    /// Uma conta nova. `low`: `None` se não pede nada. Devolve se já passou de um começo.
    fn step(&mut self, low: Option<bool>, now: Duration) -> bool {
        let since = std::mem::replace(&mut self.at, now);
        if self.idle.is_some_and(|at| now >= at + IDLE) || low == Some(false) {
            self.time = Duration::ZERO;
        }
        self.idle = low.is_none().then(|| self.idle.unwrap_or(now));
        // Com vídeo no ar há uma conta por segundo: um buraco maior foi uma queda.
        if low == Some(true) && now <= since + STEP * 2 {
            self.time += now - since;
        }
        low == Some(true) && self.time >= START
    }
}

/// O limite de uma pessoa.
#[derive(Debug)]
struct Pace {
    /// Quanto dá pra gastar com ela, contando a voz.
    bps: f64,
    /// O que está sendo gasto.
    cost: u64,
    /// O que está recebendo.
    sends: Sends,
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
    /// O que a última medida disse: a banda, e se havia fila.
    band: Option<f64>,
    queued: bool,
    /// Já deu fila perto do mínimo das duas imagens.
    tight: bool,
    /// Se queria a câmera e a tela na última conta, e se recebia a câmera.
    wanted: (bool, bool),
    had_cam: bool,
    /// Abriu a tela com a câmera no ar: até quando segurar a câmera.
    hold: Option<Duration>,
    /// Ligou a segunda imagem com a primeira já pedida, e ela ainda não chegou.
    late: bool,
    /// Desde quando falta uma imagem pedida.
    off: Option<Duration>,
}

impl Pace {
    fn new() -> Self {
        Self {
            bps: VOICE as f64,
            cost: VOICE,
            sends: Sends::default(),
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
            band: None,
            queued: false,
            tight: false,
            wanted: (false, false),
            had_cam: false,
            hold: None,
            late: false,
            off: None,
        }
    }

    /// O que mandar agora. Quem acabou de abrir a tela espera ela caber junto com a câmera.
    fn asked(&mut self, ask: &Ask, careful: bool, now: Duration) -> Ask {
        if ask.screen.is_some() && !self.wanted.1 && self.had_cam {
            self.hold = Some(now + HOLD);
        }
        let both = ask.cam.is_some() && ask.fit(self.bps, careful).0 <= LIGHT_BOTH;
        self.hold = self.hold.filter(|until| !both && now < *until);
        if self.hold.is_none() {
            return *ask;
        }
        Ask {
            screen: None,
            screen_sound: false,
            ..*ask
        }
    }

    /// Com mais gente recebendo, quem já não aguentou só volta com folga.
    fn careful(&self, room: &Room) -> bool {
        self.tight && !room.alone
    }

    /// Nada reclamou desta internet há um bom tempo.
    fn is_clean(&self, now: Duration) -> bool {
        let recent = |at: Option<Duration>| at.is_some_and(|at| now < at + CLEAN);
        !self.weak && self.ceiling.is_none() && !recent(self.bad) && !recent(self.fell)
    }

    /// Se é a internet que não deixa gastar `need` com ela.
    fn is_internet(&self, need: u64, now: Duration) -> bool {
        self.bps < need as f64
            && (self.queued
                || self.fell.is_some_and(|at| now < at + TOO_SOON)
                || self.ceiling.is_some_and(|(_, until)| now < until)
                || self.band.is_some_and(|band| band * 1.1 < need as f64))
    }

    /// Conta uma medida nova.
    fn step(&mut self, ask: &Ask, m: &Measure, room: &mut Room, now: Duration) {
        let careful = self.careful(room);
        self.seen = Some(now);
        // Se a banda é só um piso, quem limita é a imagem, e não a internet.
        self.band = m.up_bps.filter(|_| !m.up_floor).map(|bps| bps as f64);
        self.queued = m.queue_ms.is_some_and(|queue| queue > FREE_MS);
        // A voz sozinha já mede a fila. Sem isso não se sabe nada: não começa nem muda.
        let Some(queue) = m.queue_ms else {
            self.good = None;
            return;
        };
        let first = ask.least(if ask.screen.is_some() { 3 } else { LIGHT_BOTH });
        // As duas imagens na taxa mais baixa.
        let both = ask
            .cam
            .and(ask.screen)
            .map(|_| ask.least(LIGHT_BOTH) as f64);
        // Uma queda leve para aí antes de tirar a câmera. Se não bastar, a próxima tira. Com
        // mais gente recebendo, todas parariam ali juntas, e a voz é que esperaria.
        let rest = both.filter(|both| room.alone && self.cost as f64 > both * 1.1);
        let recent = |at: Option<Duration>, time| at.is_some_and(|at| now < at + time);
        if queue >= BUSY_MS || m.loss.is_some_and(|loss| loss >= LOSS) {
            self.good = None;
            let very = queue >= VERY_BUSY_MS;
            self.bad = Some(now);
            let cost = self.cost as f64;
            self.tight |= self.cost > VOICE && both.is_some_and(|both| cost <= both * NEAR);
            if very || !recent(self.fell, SETTLE) {
                let rest = rest.filter(|_| !very);
                self.fall(if very { 0.5 } else { 0.8 }, rest, now);
            }
            return;
        }
        // O `jambo-core` solta o vídeo no ritmo da banda: acima dela não há fila no caminho, mas
        // a imagem espera aqui até ser jogada fora.
        let band = m.up_bps.map(|bps| bps as f64);
        let limit = band.filter(|_| !m.up_floor);
        if let Some(band) = limit.filter(|band| self.cost > first && *band < self.cost as f64 * 0.8)
        {
            self.good = None;
            let rest = rest.filter(|rest| *rest <= band);
            self.fall(band * 0.8 / self.cost as f64, rest, now);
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
            (self.weak, self.tight, self.calm) = (false, false, CALM);
        }
        self.ceiling = self.ceiling.filter(|(_, until)| now < *until);
        if first == VOICE {
            self.bps = VOICE as f64; // Nada pra mandar: da próxima vez começa de baixo.
            if self.ceiling.is_none() && !recent(self.fell, TOO_SOON) {
                self.fell = None; // E começar de baixo não é a internet que piorou.
            }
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
        let cuts = (ask.floor()..ALL).map(|cut| ask.need(cut, careful) as u64);
        let above = cuts.filter(|need| *need > self.cost).min();
        let grow = if self.bps < self.held * KNOWN {
            REGROW
        } else if self.is_clean(now) && !recent(room.fell, CLEAN) {
            FAST
        } else {
            GROW
        };
        let reach = (self.cost as f64 * grow).max(above.unwrap_or(0) as f64);
        // Um piso não segura: sobe experimentando, e a fila ou a perda é que dizem até onde.
        let mut next = (self.bps * grow)
            .min(limit.unwrap_or(f64::INFINITY) * 1.1)
            .min(reach);
        // Ligou a segunda imagem agora, e ela cabe na taxa mais baixa: entra de uma vez.
        let missing = both.filter(|both| (self.cost as f64) < *both && band * 0.8 >= *both);
        if let Some(both) = missing.filter(|_| room.alone && self.late) {
            next = next.max(both);
        }
        if let Some((need, since)) = self.stuck {
            // A banda medida já cresceu o que dava com a leve, e a boa está logo ali.
            if now >= since + STUCK && (m.up_floor || band >= self.cost as f64 * 1.7) {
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

    /// `rest`: não passa daqui pra baixo.
    fn fall(&mut self, by: f64, rest: Option<f64>, now: Duration) {
        let cost = self.cost as f64;
        if self.raised.take().is_some_and(|at| now < at + TOO_SOON) {
            self.ceiling = Some((cost * 0.8, now + self.calm));
            self.calm = (self.calm * 2).min(MAX_CALM);
            self.weak = true;
            self.held = 0.0;
        } else {
            self.held = self.held.max(cost);
        }
        self.bps = (self.bps.min(cost) * by).max(rest.unwrap_or(VOICE as f64));
        self.fell = Some(now);
    }
}

/// O que cada pessoa quer, a última medida dela e quando ela chegou.
pub(crate) type Asks = BTreeMap<PeerId, (Ask, Measure, Option<Duration>)>;

/// O limite da soma: todas as ligações saem pela mesma internet.
#[derive(Debug)]
struct Room {
    total: f64,
    /// Só uma pessoa quer imagem.
    alone: bool,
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
            alone: false,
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

/// Quem recebe isto no lugar do que pediu nota a diferença?
fn is_visible(rates: &Rates, ask: &Ask, sends: Sends) -> bool {
    let videos = [
        (Video::Cam, ask.cam, sends.cam),
        (Video::Screen, ask.screen, sends.screen),
    ];
    videos.into_iter().any(|(kind, good, level)| {
        let Some(good) = good else {
            return false;
        };
        let light = light_of(kind, good);
        let hoped = if ask.relayed { light } else { good };
        let rate = rates.get(&(kind, level)).copied().unwrap_or(0);
        level == Level::Off
            || level == Level::Light && hoped != light
            || (rate as f64) < f64::from(hoped.bitrate) * FINE
    })
}

#[derive(Debug, Default)]
pub(crate) struct Budget {
    people: BTreeMap<PeerId, Pace>,
    /// A taxa de cada compressão ligada.
    rates: Rates,
    room: Room,
    low: BTreeMap<PeerId, Low>,
}

impl Budget {
    pub fn plan(&mut self, asks: &Asks, now: Duration) -> BTreeMap<PeerId, Plan> {
        self.people.retain(|id, _| asks.contains_key(id));
        self.room.total = self.people.values().map(|pace| pace.cost as f64).sum();
        let total = self.room.total;
        let wants = |(ask, ..): &&(Ask, _, _)| ask.cam.or(ask.screen).is_some();
        let wanting = asks.values().filter(wants).count();
        self.room.alone = wanting == 1;
        for (id, (ask, m, at)) in asks {
            let pace = self.people.entry(id.clone()).or_insert_with(Pace::new);
            let both = ask.cam.is_some() && ask.screen.is_some();
            pace.late |= both && pace.wanted.0 != pace.wanted.1;
            if let Some(at) = at.filter(|at| pace.seen != Some(*at)) {
                pace.step(ask, m, &mut self.room, at);
            }
        }
        self.room.total = total;
        let bad = |pace: &&Pace| pace.bad.is_some_and(|at| now < at + STEP);
        let bad = self.people.values().filter(bad).count();
        self.room.check(bad, asks.len(), now);

        let mut fits: BTreeMap<&PeerId, (Ask, Cut, Rates)> = BTreeMap::new();
        for (id, (ask, ..)) in asks {
            let Some(pace) = self.people.get_mut(id) else {
                continue;
            };
            let careful = pace.careful(&self.room);
            let ask = pace.asked(ask, careful, now);
            let (cut, rates) = ask.fit(pace.bps, careful);
            fits.insert(id, (ask, cut, rates));
        }
        for kind in [Video::Screen, Video::Cam] {
            self.welcome(&mut fits, kind, now);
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
            for (id, (ask, cut, wanted)) in &mut fits {
                let short = wanted.get(&key).is_some_and(|r| *r < rate - rate / 20);
                let Some(pace) = self.people.get(*id).filter(|_| short) else {
                    continue;
                };
                if level == Level::Good {
                    wanted.insert(key, rate);
                    stuck.insert(id, ask.cost(*cut, wanted));
                }
                // Sem a câmera, talvez a tela chegue na taxa dos outros.
                let alone = |c| c == ALL - 1 && ask.cost(c, &rates) as f64 <= pace.bps;
                let without = |c| ask.videos(c).all(|(k, l, _)| (k, l) != key);
                let careful = pace.careful(&self.room);
                let fits = |c| ask.need(c, careful) <= pace.bps && without(c) || alone(c);
                *cut = (*cut + 1..ALL).find(|c| fits(*c)).unwrap_or(ALL);
                // A taxa cheia passa um pouco do limite, mas é a que os outros recebem.
                let full = ask.full(*cut) as f64;
                let bps = if full <= pace.bps * 1.1 {
                    full
                } else {
                    pace.bps
                };
                *wanted = ask.split(*cut, bps);
            }
        }
        self.rates = rates;
        self.low.retain(|_, low| now < low.at + GONE);

        let others = u32::try_from(wanting).unwrap_or(u32::MAX).saturating_sub(1);
        let turns = TURN.saturating_mul(others);
        let mut plans = BTreeMap::new();
        for (id, (now_ask, cut, _)) in &fits {
            let (Some((ask, ..)), Some(pace)) = (asks.get(*id), self.people.get_mut(*id)) else {
                continue;
            };
            let cost = now_ask.cost(*cut, &self.rates);
            if cost > pace.cost {
                pace.raised = Some(now);
            }
            pace.cost = cost;
            pace.sends = now_ask.sends(*cut);
            let since = pace.stuck.map_or(now, |(_, since)| since);
            pace.stuck = stuck.get(*id).map(|need| (*need, since));
            let less = cost < ask.full(0);
            let sends = now_ask.sends(*cut);
            let visible = is_visible(&self.rates, ask, sends);
            let asks_any = ask.cam.or(ask.screen).is_some();
            let low = self.low.entry((*id).clone()).or_default();
            let long = low.step(asks_any.then_some(visible), now);
            let reason = if ask.relayed && cost >= ask.full(LIGHT_BOTH) {
                Some(CutReason::Relay)
            } else if pace.fell.is_some() || long && pace.is_internet(ask.least(0), now) {
                Some(CutReason::Internet)
            } else {
                // Subindo pela primeira vez não é problema: está só começando.
                long.then_some(CutReason::Held)
            };
            pace.wanted = (ask.cam.is_some(), ask.screen.is_some());
            pace.had_cam = sends.cam != Level::Off;
            let off = ask.cam.is_some() && sends.cam == Level::Off
                || ask.screen.is_some() && sends.screen == Level::Off;
            pace.off = off.then(|| pace.off.unwrap_or(now));
            pace.late &= off && pace.wanted == (true, true);
            let turns = if pace.fell.is_none() {
                turns
            } else {
                Duration::ZERO
            };
            let stopped = pace.off.is_some_and(|at| now >= at + STOPPED + turns);
            let internet = pace.is_internet(ask.least(LIGHT_BOTH), now);
            let cut = match reason {
                _ if stopped && internet => Some(CutReason::Internet),
                _ if stopped => Some(CutReason::Held),
                reason => reason.filter(|_| less),
            };
            let plan = Plan {
                sends,
                cut,
                stopped,
                visible,
            };
            plans.insert((*id).clone(), plan);
        }
        plans
    }

    /// Quem chega agora na boa entra com o que já saía pra todos dividido por igual. Entrando na
    /// taxa mais baixa, que é onde a subida dele está, a imagem de quem já via cairia com ele.
    fn welcome(
        &mut self,
        fits: &mut BTreeMap<&PeerId, (Ask, Cut, Rates)>,
        kind: Video,
        now: Duration,
    ) {
        let good = (kind, Level::Good);
        let (mut new, mut sum, mut people, mut least) = (Vec::new(), 0, 0, u64::MAX);
        for (id, (.., rates)) in fits.iter() {
            let (Some(rate), Some(pace)) = (rates.get(&good), self.people.get(*id)) else {
                continue;
            };
            let level = match kind {
                Video::Cam => pace.sends.cam,
                Video::Screen => pace.sends.screen,
            };
            let before = self.rates.get(&(kind, level)).copied().unwrap_or(0);
            if level == Level::Good {
                least = least.min(*rate);
            } else if pace.is_clean(now) && pace.band.is_none() {
                new.push(*id);
            } else {
                continue;
            }
            sum += before;
            people += 1;
        }
        if least == u64::MAX {
            return; // Ninguém via ainda: sobem juntos, de baixo.
        }
        let share = (sum / people).min(least);
        for id in new {
            let (Some((ask, cut, rates)), Some(pace)) = (fits.get_mut(id), self.people.get_mut(id))
            else {
                continue;
            };
            if rates.get(&good).is_some_and(|rate| *rate < share) {
                rates.insert(good, share);
                pace.bps = pace.bps.max(ask.cost(*cut, rates) as f64);
            }
        }
    }

    /// A taxa de uma compressão, que é uma só pra todos que recebem ela: a menor entre os que
    /// estão subindo. Quem já não aguentou uma taxa dessas só conta se estiver perto.
    fn common(
        &self,
        fits: &BTreeMap<&PeerId, (Ask, Cut, Rates)>,
        key: (Video, Level),
    ) -> Option<u64> {
        let wanted = fits.iter().filter_map(|(id, (.., rates))| {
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
