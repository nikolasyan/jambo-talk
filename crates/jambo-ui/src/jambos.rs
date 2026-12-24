//! Arremesso de jambos: sai da cesta, voa pra onde o movimento apontou e estoura no quadro
//! de alguém ou, se errar, some no fundo.
//!
//! Quem mira e decide se acertou é o PC de quem arremessou. Os outros só recebem o acerto e
//! mostram o mesmo jambo voando; um erro ninguém mais vê.

use std::time::{Duration, Instant};

use iced::{Point, Rectangle, Size, Vector};
use jambo_app::{Hit, Video};

use crate::{
    art::Picture,
    gpu::sprites::Sprite,
    motion::{mix, part, Curve, EASE_IN, EASE_OUT},
    theme::hex,
    widgets::{basket::Hand, spot::Places},
};

/// Só o finalzinho do movimento conta como embalo.
const SWING: Duration = Duration::from_millis(90);
/// Quanto do embalo da mão vira velocidade, e o teto dela em px/ms.
const POWER: f32 = 0.62;
const MAX_SPEED: f32 = 1.9;
/// Puxa pra baixo o tempo todo, em px/ms².
const GRAVITY: f32 = 0.0018;
/// Giro até chegar nos quadros, em graus.
const SPIN: f32 = 540.0;
/// Tempo de voo: curto pra quem só solta em cima, cheio pra quem arremessa.
const DROP_MS: f32 = 180.0;
const THROW_MS: f32 = 700.0;
/// Quanto dura a queda no fundo.
const VOID_MS: f32 = 2400.0;
/// Intervalo mínimo entre dois arremessos.
const COOLDOWN: Duration = Duration::from_millis(200);
const SPLAT_MS: f32 = 5000.0;
const MAX_PER_TILE: usize = 8;
const MAX_FLIGHTS: usize = 24;
const MAX_LOST: usize = 12;

const SIZE: f32 = 44.0;
/// Tamanho na mão e ao chegar na altura dos quadros.
const NEAR: f32 = 1.45;
const FAR: f32 = 0.8;

/// O nome da área da chamada em `Places`.
pub const CALL: &str = "call";
/// Como começa o nome de cada quadro em `Places`.
pub const TILE: &str = "tile:";

/// O nome de um quadro em `Places`.
pub fn tile_key(id: &str, kind: Video) -> String {
    let kind = match kind {
        Video::Cam => "cam",
        Video::Screen => "screen",
    };
    format!("{TILE}{id}:{kind}")
}

fn parse_tile(key: &str) -> Option<(String, Video)> {
    let (id, kind) = key.strip_prefix(TILE)?.rsplit_once(':')?;
    let kind = if kind == "screen" {
        Video::Screen
    } else {
        Video::Cam
    };
    Some((id.to_owned(), kind))
}

#[derive(Debug, Clone, PartialEq)]
struct Flight {
    start: Instant,
    from: Point,
    /// Ao sair da mão, em px/ms.
    speed: Vector,
    /// Quanto leva até a altura dos quadros.
    ms: f32,
    /// Veio de outra pessoa: o alvo já está decidido.
    hit: Option<Hit>,
}

/// Passou da altura dos quadros e segue caindo, por trás deles.
#[derive(Debug, Clone, PartialEq)]
struct Lost {
    start: Instant,
    at: Point,
    speed: Vector,
    /// Graus por ms.
    spin: f32,
}

#[derive(Debug, Clone, PartialEq)]
struct Splat {
    start: Instant,
    hit: Hit,
}

#[derive(Debug, Default)]
pub struct Jambos {
    held: Option<Point>,
    samples: Vec<(Point, Instant)>,
    last_throw: Option<Instant>,
    flights: Vec<Flight>,
    lost: Vec<Lost>,
    splats: Vec<Splat>,
}

fn ms_since(from: Instant, now: Instant) -> f32 {
    now.saturating_duration_since(from).as_secs_f32() * 1000.0
}

fn after(from: Instant, ms: f32) -> Instant {
    from + Duration::from_millis(ms.max(0.0).round() as u64)
}

/// Onde o jambo está depois de `t` ms no ar.
fn position(from: Point, speed: Vector, t: f32) -> Point {
    Point::new(
        from.x + speed.x * t,
        from.y + speed.y * t + GRAVITY * t * t / 2.0,
    )
}

/// Gira pro lado em que vai.
fn turn(speed: Vector) -> f32 {
    if speed.x < 0.0 {
        -1.0
    } else {
        1.0
    }
}

fn fruit(at: Point, scale: f32, degrees: f32, opacity: f32) -> (Sprite, Rectangle) {
    let mut sprite = Sprite::picture(Picture::Jambo);
    sprite.turn = degrees.to_radians();
    sprite.opacity = opacity;
    sprite.drawn_at = Some(SIZE * NEAR);
    let size = SIZE * scale;
    let corner = Point::new(at.x - size / 2.0, at.y - size / 2.0);
    (sprite, Rectangle::new(corner, Size::new(size, size)))
}

/// Mantém os últimos `max`.
fn cap<T>(list: &mut Vec<T>, max: usize) {
    if list.len() > max {
        list.drain(..list.len() - max);
    }
}

impl Jambos {
    pub fn holding(&self) -> bool {
        self.held.is_some()
    }

    pub fn cancel(&mut self) {
        self.held = None;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn hand(&mut self, hand: Hand, now: Instant) {
        match hand {
            Hand::Grab(at) => {
                self.samples = vec![(at, now)];
                self.held = Some(at);
            }
            Hand::Move(at) => self.follow(at, now),
            Hand::Release(at, over_basket) => self.release(at, over_basket, now),
        }
    }

    fn follow(&mut self, at: Point, now: Instant) {
        if self.held.is_some() {
            self.samples
                .retain(|(_, t)| now.saturating_duration_since(*t) < SWING);
            self.samples.push((at, now));
            self.held = Some(at);
        }
    }

    /// Parado em cima da cesta, o jambo só volta pra ela.
    fn release(&mut self, at: Point, over_basket: bool, now: Instant) {
        self.follow(at, now);
        let (Some(_), Some((first, t))) = (self.held.take(), self.samples.first().copied()) else {
            return;
        };
        let span = ms_since(t, now).max(24.0);
        let swing = (at - first) * (1.0 / span);
        let speed = swing.x.hypot(swing.y);
        let early = |last: Instant| now.saturating_duration_since(last) < COOLDOWN;
        if (over_basket && speed < 0.3) || self.last_throw.is_some_and(early) {
            return;
        }
        self.last_throw = Some(now);
        let power = if speed > 0.0 {
            (speed * POWER).min(MAX_SPEED) / speed
        } else {
            0.0
        };
        self.launch(Flight {
            start: now,
            from: at,
            speed: swing * power,
            ms: DROP_MS + (THROW_MS - DROP_MS) * speed.min(1.0),
            hit: None,
        });
    }

    fn launch(&mut self, flight: Flight) {
        self.flights.push(flight);
        cap(&mut self.flights, MAX_FLIGHTS);
    }

    /// Alguém do canal acertou alguém: mostra o mesmo jambo aqui. `still` pula o voo.
    pub fn receive(
        &mut self,
        from: &str,
        hit: &Hit,
        places: &Places,
        window: Size,
        still: bool,
        now: Instant,
    ) {
        let part = 0.0..=1.0;
        if !part.contains(&hit.x) || !part.contains(&hit.y) {
            return;
        }
        // Se o quadro pedido estiver escondido, vale o outro da mesma pessoa.
        let find = |id: &str, kind: Video| {
            let other = match kind {
                Video::Cam => Video::Screen,
                Video::Screen => Video::Cam,
            };
            [kind, other]
                .into_iter()
                .find_map(|kind| Some((kind, places.get(&tile_key(id, kind))?)))
        };
        let Some((kind, tile)) = find(&hit.at, hit.kind) else {
            return;
        };
        let hit = Hit {
            kind,
            ..hit.clone()
        };
        let to = Point::new(tile.x + tile.width * hit.x, tile.y + tile.height * hit.y);
        let within = |key: &str| places.seen(key).is_some_and(|area| area.contains(to));
        if still || !within(CALL) || !within(&tile_key(&hit.at, kind)) {
            self.splash(hit, now);
            return;
        }
        let thrower = find(from, Video::Cam)
            .filter(|(kind, _)| from != hit.at && places.seen(&tile_key(from, *kind)).is_some());
        let start = thrower.map_or(
            Point::new(window.width + 30.0, window.height * 0.8),
            |(_, tile)| tile.center(),
        );
        // O alvo já está decidido: acha o lançamento que chega nele.
        let way = to - start;
        let ms = (420.0 + way.x.hypot(way.y) * 0.35).min(THROW_MS + 100.0);
        self.launch(Flight {
            start: now,
            from: start,
            speed: Vector::new(way.x / ms, way.y / ms - GRAVITY * ms / 2.0),
            ms,
            hit: Some(hit),
        });
    }

    fn splash(&mut self, hit: Hit, now: Instant) {
        let same = |s: &Splat| s.hit.at == hit.at && s.hit.kind == hit.kind;
        if self.splats.iter().filter(|s| same(s)).count() >= MAX_PER_TILE {
            if let Some(oldest) = self.splats.iter().position(same) {
                self.splats.remove(oldest);
            }
        }
        self.splats.push(Splat { start: now, hit });
    }

    /// Passa o tempo e devolve os acertos seus, pra contar pra quem está no canal. `still`
    /// acaba o voo na hora.
    pub fn tick(&mut self, places: &Places, still: bool, now: Instant) -> Vec<Hit> {
        self.lost.retain(|l| after(l.start, VOID_MS) > now);
        self.splats.retain(|s| after(s.start, SPLAT_MS) > now);
        let over = |f: &Flight| still || after(f.start, f.ms) <= now;
        let (landed, flying) = std::mem::take(&mut self.flights)
            .into_iter()
            .partition(over);
        self.flights = flying;
        let mut hits = Vec::new();
        for flight in landed {
            self.land(flight, places, still, now, &mut hits);
        }
        hits
    }

    /// O voo acabou: estoura no quadro que estiver ali ou segue pro fundo.
    fn land(
        &mut self,
        flight: Flight,
        places: &Places,
        still: bool,
        now: Instant,
        hits: &mut Vec<Hit>,
    ) {
        if let Some(hit) = flight.hit {
            self.splash(hit, now);
            return;
        }
        let to = position(flight.from, flight.speed, flight.ms);
        let in_view = places.get(CALL).is_some_and(|call| call.contains(to));
        let tile = places.at(to, TILE).filter(|_| in_view);
        if let Some(((at, kind), tile)) =
            tile.and_then(|(key, bounds)| Some((parse_tile(&key)?, bounds)))
        {
            let hit = Hit {
                at,
                kind,
                x: ((to.x - tile.x) / tile.width).clamp(0.0, 1.0),
                y: ((to.y - tile.y) / tile.height).clamp(0.0, 1.0),
            };
            self.splash(hit.clone(), now);
            hits.push(hit);
        } else if !still {
            // Não para no ar: chega no fundo com a velocidade que tinha.
            self.lost.push(Lost {
                start: now,
                at: to,
                speed: Vector::new(flight.speed.x, flight.speed.y + GRAVITY * flight.ms),
                spin: turn(flight.speed) * SPIN / flight.ms,
            });
            cap(&mut self.lost, MAX_LOST);
        }
    }

    /// Quando é a próxima mudança: um voo que chega, um respingo que some.
    pub fn deadline(&self) -> Option<Instant> {
        let flights = self.flights.iter().map(|f| after(f.start, f.ms));
        let lost = self.lost.iter().map(|l| after(l.start, VOID_MS));
        let splats = self.splats.iter().map(|s| after(s.start, SPLAT_MS));
        flights.chain(lost).chain(splats).min()
    }

    pub fn flying(&self) -> bool {
        !self.flights.is_empty()
    }

    pub fn falling(&self) -> bool {
        !self.lost.is_empty()
    }

    /// Os que estão no ar e o da mão, por cima de tudo.
    pub fn front(&self, now: Instant) -> Vec<(Sprite, Rectangle)> {
        let flights = self.flights.iter().map(|f| {
            let t = (ms_since(f.start, now) / f.ms).min(1.0);
            let at = position(f.from, f.speed, t * f.ms);
            fruit(at, mix(NEAR, FAR, t), turn(f.speed) * SPIN * t, 1.0)
        });
        let held = self.held.map(|at| fruit(at, NEAR, -8.0, 1.0));
        flights.chain(held).collect()
    }

    /// Os que erraram, no fundo da chamada: seguem com a velocidade que tinham e continuam
    /// caindo, cada vez mais longe. Tudo encolhe em direção ao centro, como em perspectiva.
    pub fn void(&self, area: Rectangle, now: Instant) -> Vec<(Sprite, Rectangle)> {
        let center = Point::new(area.center_x(), area.y + area.height * 0.45);
        let fall = |l: &Lost| {
            let ms = ms_since(l.start, now).min(VOID_MS);
            let secs = ms / 1000.0;
            // A distância começa devagar, pra emendar com o voo sem tranco.
            let depth = 2.6 * secs * secs;
            let at = position(l.at, l.speed, ms);
            let at = center + (at - center) * (1.0 / (1.0 + depth));
            let opacity = 1.0 - part(ms / VOID_MS, 0.6, 0.4);
            let turned = turn(l.speed) * SPIN + l.spin * ms;
            fruit(at, FAR / (1.0 + 1.1 * secs + depth), turned, opacity)
        };
        self.lost.iter().map(fall).collect()
    }

    /// Desde quando o quadro treme do último acerto.
    pub fn shake(&self, id: &str, kind: Video) -> Option<Instant> {
        self.splats_on(id, kind).map(|s| s.start).max()
    }

    pub fn splashed(&self, id: &str, kind: Video) -> bool {
        self.splats_on(id, kind).next().is_some()
    }

    fn splats_on<'a>(&'a self, id: &'a str, kind: Video) -> impl Iterator<Item = &'a Splat> + 'a {
        let mine = move |s: &&Splat| s.hit.at == id && s.hit.kind == kind;
        self.splats.iter().filter(mine)
    }

    /// Os estourados num quadro: escorrem e somem em poucos segundos.
    pub fn splats(
        &self,
        (id, kind): (&str, Video),
        tile: Rectangle,
        still: bool,
        now: Instant,
    ) -> Vec<(Sprite, Rectangle)> {
        let mut out = Vec::new();
        for splat in self.splats_on(id, kind) {
            // Parado, aparece já estourado e some no fim.
            let ms = if still {
                300.0
            } else {
                ms_since(splat.start, now)
            };
            let size = (tile.width * 0.26).clamp(44.0, 120.0);
            let grown = mix(0.2, 1.0, Curve(0.2, 1.6, 0.5, 1.0).at(part(ms, 0.0, 220.0)));
            let (slid, opacity) = match ms / SPLAT_MS {
                t if t < 0.7 => (0.05 * EASE_IN.at(t / 0.7), 1.0),
                t => {
                    let end = EASE_IN.at((t - 0.7) / 0.3);
                    (mix(0.05, 0.12, end), 1.0 - end)
                }
            };
            let center = Point::new(
                tile.x + splat.hit.x * tile.width,
                tile.y + splat.hit.y * tile.height + slid * size,
            );
            let long = mix(0.1, 1.0, EASE_OUT.at(part(ms, 150.0, 2600.0)));
            for (left, length) in [(0.38, 1.0), (0.57, 0.65)] {
                let mut drip = Sprite::picture(Picture::Block);
                (drip.tint, drip.opacity) = (Some(hex(0xce1f4d)), opacity);
                let (width, height) = (size * 0.08 * grown, size * 0.75 * length * long * grown);
                let x = center.x + (left - 0.5) * size * grown;
                let y = center.y + 0.05 * size * grown;
                let body = Rectangle::new(Point::new(x, y), Size::new(width, height));
                // A ponta redonda da gota.
                let mut tip = drip.clone();
                tip.round = true;
                let round = Rectangle::new(
                    Point::new(x, y + height - width / 2.0),
                    Size::new(width, width),
                );
                out.extend([(drip, body), (tip, round)]);
            }
            let mut sprite = Sprite::picture(Picture::Splat);
            sprite.opacity = opacity;
            sprite.drawn_at = Some(size);
            // O giro sai do lugar do acerto: é o mesmo em todos os PCs.
            let seed = ((splat.hit.x * 7.0 + splat.hit.y * 13.0) * 360.0).round() % 120.0;
            sprite.turn = (seed - 60.0).to_radians();
            let size = size * grown;
            let corner = Point::new(center.x - size / 2.0, center.y - size / 2.0);
            out.push((sprite, Rectangle::new(corner, Size::new(size, size))));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> Places {
        let places = Places::default();
        let rect = |x, y, w, h| Rectangle::new(Point::new(x, y), Size::new(w, h));
        places.set(CALL, rect(272.0, 0.0, 700.0, 700.0));
        places.set(
            &tile_key("bia", Video::Cam),
            rect(300.0, 100.0, 320.0, 200.0),
        );
        places
    }

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn soltar_em_cima_de_alguem_acerta_e_o_respingo_some() {
        let (mut j, places, t0) = (Jambos::default(), places(), Instant::now());
        let over = Point::new(460.0, 180.0);
        j.hand(Hand::Grab(Point::new(1100.0, 650.0)), t0);
        j.hand(Hand::Move(over), at(t0, 500));
        j.hand(Hand::Release(over, false), at(t0, 800));
        assert!(j.flying() && !j.holding());
        assert_eq!(j.deadline(), Some(at(t0, 980)));
        assert_eq!(j.tick(&places, false, at(t0, 900)), []);
        let hits = j.tick(&places, false, at(t0, 980));
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].at.as_str(), hits[0].kind), ("bia", Video::Cam));
        // Caiu um pouco no caminho.
        assert!((hits[0].x - 0.5).abs() < 0.01 && hits[0].y > 0.4 && hits[0].y < 0.6);
        assert!(j.splashed("bia", Video::Cam) && !j.splashed("bia", Video::Screen));
        j.tick(&places, false, at(t0, 6000));
        assert_eq!(j.deadline(), None);
    }

    #[test]
    fn quem_erra_ve_o_jambo_cair_no_fundo_e_ninguem_fica_sabendo() {
        let (mut j, places, t0) = (Jambos::default(), places(), Instant::now());
        j.hand(Hand::Grab(Point::new(900.0, 600.0)), t0);
        j.hand(Hand::Release(Point::new(900.0, 600.0), false), at(t0, 400));
        assert_eq!(j.tick(&places, false, at(t0, 1200)), []);
        assert!(j.falling());
        j.tick(&places, false, at(t0, 4000));
        assert!(!j.falling() && j.deadline().is_none());
    }

    #[test]
    fn parado_em_cima_da_cesta_volta_pra_ela_e_nao_da_pra_metralhar() {
        let (mut j, t0) = (Jambos::default(), Instant::now());
        let basket = Point::new(1080.0, 650.0);
        j.hand(Hand::Grab(basket), t0);
        j.hand(Hand::Release(basket, true), at(t0, 300));
        assert!(!j.flying());
        for ms in [400, 450, 500] {
            j.hand(Hand::Grab(basket), at(t0, ms));
            j.hand(Hand::Release(basket, false), at(t0, ms + 10));
        }
        assert_eq!(j.flights.len(), 1);
    }

    #[test]
    fn o_jambo_dos_outros_chega_onde_disseram() {
        let (mut j, places, t0) = (Jambos::default(), places(), Instant::now());
        let window = Size::new(1200.0, 720.0);
        let hit = |x: f32, kind| Hit {
            at: "bia".into(),
            kind,
            x,
            y: 0.25,
        };
        // A tela dela não está à vista: vale a câmera.
        j.receive("caio", &hit(0.5, Video::Screen), &places, window, false, t0);
        let flight = &j.flights[0];
        let end = position(flight.from, flight.speed, flight.ms);
        assert!((end.x - 460.0).abs() < 0.1 && (end.y - 150.0).abs() < 0.1);
        assert_eq!(j.tick(&places, false, at(t0, 900)), []);
        assert!(j.splashed("bia", Video::Cam));
        // Lixo da rede e quem não está à vista não fazem nada.
        j.clear();
        j.receive(
            "caio",
            &hit(f32::NAN, Video::Cam),
            &places,
            window,
            false,
            t0,
        );
        j.receive("caio", &hit(7.0, Video::Cam), &places, window, false, t0);
        assert!(j.deadline().is_none());
        // Com menos movimento, estoura sem voar.
        j.receive("caio", &hit(0.5, Video::Cam), &places, window, true, t0);
        assert!(!j.flying() && j.splashed("bia", Video::Cam));
    }

    #[test]
    fn um_quadro_guarda_no_maximo_oito_respingos() {
        let (mut j, t0) = (Jambos::default(), Instant::now());
        for i in 0..20 {
            let hit = Hit {
                at: "bia".into(),
                kind: Video::Cam,
                x: 0.05 * i as f32,
                y: 0.5,
            };
            j.splash(hit, t0);
        }
        assert_eq!(j.splats.len(), MAX_PER_TILE);
    }
}
