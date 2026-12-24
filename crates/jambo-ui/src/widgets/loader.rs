//! O carregamento: a Terra girando e um jambo em órbita. Com a animação desligada em
//! Ajustes, uma rodinha simples.
//!
//! Surpresa: clicar na Terra chama um meteoro, que faz ela em pedaços. Os cacos somem aos
//! poucos e tudo recomeça.

use std::time::Instant;

use iced::{
    advanced::{
        layout, mouse, renderer,
        widget::{tree, Tree, Widget},
        Clipboard, Layout, Shell,
    },
    widget::column,
    window, Alignment, Element, Event, Length, Point, Rectangle, Size, Theme,
};

use super::Line;
use crate::{
    art::Picture,
    gpu::sprites::Sprite,
    motion::{mix, part, Curve, EASE_IN, EASE_OUT},
    shards::{self, IMPACT},
    theme::{hex, FAINT, MUTED, SEMI},
};

/// Uma volta do jambo, em segundos. A Terra leva três vezes isso.
const TURN: f32 = 3.2;
/// A inclinação da órbita: quanto da altura dela aparece, e quanto vira distância.
const TILT: (f32, f32) = (0.309, 0.951);
/// O meteoro bate, e a Terra volta.
const HIT: f32 = 0.55;
const BOOM: f32 = 3.2;
const BACK: f32 = 0.7;

pub struct Loader {
    size: f32,
    fancy: bool,
    still: bool,
}

/// A Terra (ou a rodinha), com um texto embaixo. `still` deixa parado.
pub fn loader<'a, Message: 'a>(
    size: f32,
    label: impl Into<String>,
    fancy: bool,
    still: bool,
) -> Element<'a, Message> {
    let loader = Loader { size, fancy, still };
    let label = Line::new(label, 13.0).font(SEMI).color(MUTED);
    column![Element::new(loader), label]
        .spacing(14)
        .align_x(Alignment::Center)
        .into()
}

/// Só a rodinha, deste tamanho e com o traço desta grossura.
pub fn spinner<'a, Message: 'a>(size: f32, thick: f32, still: bool) -> Element<'a, Message> {
    Element::new(Spinner { size, thick, still })
}

struct Spinner {
    size: f32,
    thick: f32,
    still: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Normal,
    /// O meteoro foi chamado nesta hora.
    Boom(Instant),
    /// A Terra reaparece desde esta hora.
    Back(Instant),
}

struct State {
    start: Instant,
    now: Instant,
    phase: Phase,
}

impl State {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            start: now,
            now,
            phase: Phase::Normal,
        }
    }

    fn since(&self, from: Instant) -> f32 {
        self.now.saturating_duration_since(from).as_secs_f32()
    }

    fn advance(&mut self, now: Instant) {
        self.now = now;
        match self.phase {
            Phase::Boom(from) if self.since(from) >= BOOM => self.phase = Phase::Back(now),
            Phase::Back(from) if self.since(from) >= BACK => self.phase = Phase::Normal,
            _ => {}
        }
    }
}

const RING: f32 = 3.0;
const WHEEL: f32 = 22.0;

fn wheel(renderer: &mut iced::Renderer, bounds: Rectangle, thick: f32, secs: f32) {
    let part = (thick / bounds.width.max(1.0) * 100.0).round() as u8;
    let mut sprite = Sprite::picture(Picture::Spin(part));
    sprite.tint = Some(FAINT);
    sprite.turn = secs / 0.9 * std::f32::consts::TAU;
    sprite.draw(renderer, bounds);
}

/// Um quadrado com o centro aqui.
fn around(at: Point, size: f32) -> Rectangle {
    Rectangle::new(
        Point::new(at.x - size / 2.0, at.y - size / 2.0),
        Size::new(size, size),
    )
}

impl Loader {
    /// Tudo da cena, do fundo pra frente.
    fn scene(&self, center: Point, state: &State) -> Vec<(Sprite, Rectangle)> {
        let s = self.size;
        let secs = if self.still {
            0.0
        } else {
            state.since(state.start)
        };
        let boom = match state.phase {
            Phase::Boom(from) => Some(state.since(from)),
            _ => None,
        };
        let shown = match state.phase {
            Phase::Back(from) => EASE_OUT.at(part(state.since(from), 0.0, BACK)),
            _ => 1.0,
        };
        let mut out = Vec::new();

        // Da batida em diante, a órbita se perde.
        let lost = EASE_IN.at(boom.map_or(0.0, |t| part(t, HIT, 1.3)));
        let (fade, shrink) = (shown * (1.0 - lost), mix(1.0, 0.4, lost));
        let angle = secs / TURN * std::f32::consts::TAU;
        let ring = |rows: (f32, f32)| {
            let mut sprite = Sprite::picture(Picture::Ring);
            (sprite.rows, sprite.opacity) = (rows, fade);
            sprite.turn = angle + lost * 260_f32.to_radians();
            sprite.drawn_at = Some(s * 1.7);
            let size = Size::new(s * 1.7 * shrink, s * 1.7 * TILT.0 * shrink);
            let corner = Point::new(center.x - size.width / 2.0, center.y - size.height / 2.0);
            (sprite, Rectangle::new(corner, size))
        };
        let (sin, cos) = angle.sin_cos();
        // Atrás é negativo. Quem está mais perto parece um pouco maior.
        let near = -cos * 0.85 * TILT.1;
        let closer = 8.0 / (8.0 - near);
        let moon = {
            let mut sprite = Sprite::picture(Picture::Jambo);
            sprite.opacity = fade;
            sprite.turn = lost * 260_f32.to_radians();
            sprite.drawn_at = Some(s * 0.42);
            let at = Point::new(
                center.x + sin * 0.85 * s * closer,
                center.y - cos * 0.85 * s * TILT.0 * closer,
            );
            (sprite, around(at, s * 0.42 * closer * shrink))
        };
        out.push(ring((0.0, 0.5)));
        if near < 0.0 {
            out.push(moon.clone());
        }
        if boom.is_none_or(|t| t < HIT) {
            let globe = around(center, s);
            let mut push = |picture, bounds| {
                let mut sprite = Sprite::picture(picture);
                sprite.opacity = shown;
                if picture == Picture::Land {
                    sprite.round = true;
                    sprite.across = ((secs / (TURN * 3.0)).fract(), 0.5);
                }
                out.push((sprite, bounds));
            };
            push(Picture::Halo, around(center, s * 1.5));
            push(Picture::Globe, globe);
            push(Picture::Land, globe);
            push(Picture::Shade, globe);
        }
        if let Some(t) = boom {
            self.blast(center, t, &mut out);
        }
        out.push(ring((0.5, 1.0)));
        if near >= 0.0 {
            out.push(moon);
        }
        out
    }

    /// O meteoro, os cacos, o clarão e a onda, `t` segundos depois do clique.
    fn blast(&self, center: Point, t: f32, out: &mut Vec<(Sprite, Rectangle)>) {
        let s = self.size;
        let hit = Point::new(
            center.x + (IMPACT.0 / 100.0 - 0.5) * s,
            center.y + (IMPACT.1 / 100.0 - 0.5) * s,
        );
        let mut push = |picture, opacity: f32, turn: f32, drawn_at: f32, bounds| {
            let mut sprite = Sprite::picture(picture);
            (sprite.opacity, sprite.turn) = (opacity, turn);
            sprite.drawn_at = Some(drawn_at);
            if picture == Picture::Wave {
                sprite.tint = Some(hex(0xffd27a));
            }
            out.push((sprite, bounds));
        };
        if t < HIT {
            let done = Curve(0.5, 0.0, 0.9, 0.6).at(t / HIT);
            let left = 1.0 - done;
            let at = Point::new(hit.x + 1.9 * s * left, hit.y - 1.48 * s * left);
            let scale = mix(0.6, 1.0, done);
            let trail = s * 1.7;
            push(Picture::Trail, 1.0, 0.0, trail, around(at, trail * scale));
            let rock = s * 0.2 / 0.56;
            push(Picture::Meteor, 1.0, 0.0, rock, around(at, rock * scale));
            return;
        }
        let fly = part(t, HIT, 2.35);
        if fly < 1.0 {
            let moved = Curve(0.12, 0.7, 0.3, 1.0).at(fly);
            let opacity = 1.0 - part(fly, 0.35, 0.65);
            let scale = mix(1.0, 0.8, moved);
            for (i, shard) in (0..).zip(shards::all()) {
                let turn = shard.spin.to_radians() * moved;
                let (sin, cos) = turn.sin_cos();
                // Gira em volta do ponto da batida.
                let (dx, dy) = ((center.x - hit.x) * scale, (center.y - hit.y) * scale);
                let at = Point::new(
                    hit.x + cos * dx - sin * dy + shard.to.0 * s * moved,
                    hit.y + sin * dx + cos * dy + shard.to.1 * s * moved,
                );
                push(Picture::Shard(i), opacity, turn, s, around(at, s * scale));
            }
        }
        let flash = part(t, HIT, 0.5);
        if flash < 1.0 {
            let done = EASE_OUT.at(flash);
            let size = s * 1.5 * mix(0.3, 1.5, done);
            push(Picture::Flash, 1.0 - done, 0.0, s * 1.5, around(hit, size));
        }
        let wave = part(t, HIT, 0.8);
        if wave < 1.0 {
            let done = EASE_OUT.at(wave);
            let size = s * mix(0.3, 2.3, done);
            let opacity = 0.9 * (1.0 - done);
            push(Picture::Wave, opacity, 0.0, s * 1.3, around(hit, size));
        }
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Loader {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = if self.fancy {
            Size::new(self.size * 2.0, self.size * 1.5)
        } else {
            Size::new(WHEEL, WHEEL)
        };
        layout::atomic(limits, size.width, size.height)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if self.still {
            return;
        }
        let state: &mut State = tree.state.downcast_mut();
        let bounds = layout.bounds();
        match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                state.advance(*now);
                if bounds.intersects(viewport) {
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if self.fancy => {
                let far = cursor.position().map(|p| p.distance(bounds.center()));
                if far.is_some_and(|far| far <= self.size / 2.0) {
                    if !matches!(state.phase, Phase::Boom(_)) {
                        state.phase = Phase::Boom(state.now);
                    }
                    // O quadro da pessoa em volta também é clicável.
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if !bounds.intersects(viewport) {
            return;
        }
        let state: &State = tree.state.downcast_ref();
        if self.fancy {
            for (sprite, at) in self.scene(bounds.center(), state) {
                sprite.draw(renderer, at);
            }
        } else {
            let secs = if self.still {
                0.0
            } else {
                state.since(state.start)
            };
            wheel(renderer, bounds, RING, secs);
        }
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Spinner {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new())
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.size.into(), self.size.into())
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.size, self.size)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if !self.still && layout.bounds().intersects(viewport) {
                tree.state.downcast_mut::<State>().now = *now;
                shell.request_redraw();
            }
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let state: &State = tree.state.downcast_ref();
        wheel(
            renderer,
            layout.bounds(),
            self.thick,
            state.since(state.start),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn o_meteoro_explode_a_terra_volta_e_tudo_recomeca() {
        let mut state = State::new();
        let start = state.now;
        state.phase = Phase::Boom(start);
        let at = |secs: f32| start + Duration::from_secs_f32(secs);
        let loader = Loader {
            size: 64.0,
            fancy: true,
            still: false,
        };
        let pictures = |state: &State| -> Vec<Picture> {
            let all = loader.scene(Point::ORIGIN, state).into_iter();
            all.filter_map(|(sprite, _)| match sprite.source {
                crate::gpu::sprites::Source::Picture(picture) => Some(picture),
                crate::gpu::sprites::Source::Photo(_) => None,
            })
            .collect()
        };
        state.advance(at(0.3));
        assert!(pictures(&state).contains(&Picture::Globe));
        assert!(pictures(&state).contains(&Picture::Meteor));
        state.advance(at(0.7));
        assert!(!pictures(&state).contains(&Picture::Globe));
        assert!(pictures(&state).contains(&Picture::Shard(15)));
        state.advance(at(3.3));
        assert!(matches!(state.phase, Phase::Back(_)));
        state.advance(at(4.1));
        assert_eq!(state.phase, Phase::Normal);
    }

    #[test]
    fn o_jambo_passa_por_tras_e_pela_frente_da_terra() {
        let loader = Loader {
            size: 64.0,
            fancy: true,
            still: false,
        };
        let order = |secs: f32| {
            let mut state = State::new();
            state.now = state.start + Duration::from_secs_f32(secs);
            let scene = loader.scene(Point::ORIGIN, &state);
            let find = |wanted: Picture| {
                scene.iter().position(|(sprite, _)| {
                    sprite.source == crate::gpu::sprites::Source::Picture(wanted)
                })
            };
            find(Picture::Jambo) < find(Picture::Globe)
        };
        assert!(order(0.0));
        assert!(!order(TURN / 2.0));
    }
}
