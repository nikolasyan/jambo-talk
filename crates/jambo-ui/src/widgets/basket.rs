//! A cesta de jambos, no pé da lista de pessoas. Apertar pega um jambo, que segue o mouse;
//! soltar no embalo arremessa.

use std::time::Instant;

use iced::{
    advanced::{
        layout, mouse, renderer,
        widget::{tree, Tree, Widget},
        Clipboard, Layout, Renderer as _, Shell,
    },
    window, Element, Event, Length, Point, Rectangle, Size, Theme, Vector,
};

use crate::{
    art::Picture,
    gpu::sprites::Sprite,
    motion::{part, Curve},
};

/// O que a mão fez.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hand {
    Grab(Point),
    Move(Point),
    /// Soltou aqui, em cima da cesta ou não.
    Release(Point, bool),
}

const SIZE: Size = Size::new(132.0, 88.0);

/// Jambos à mostra na boca da cesta: posição, giro e tamanho.
const PILE: [(f32, f32, f32, f32); 5] = [
    (0.24, 14.0, -24.0, 34.0),
    (0.78, 13.0, 22.0, 34.0),
    (0.50, 3.0, 6.0, 36.0),
    (0.37, 19.0, -8.0, 38.0),
    (0.65, 19.0, 12.0, 38.0),
];
/// O que sobe um pouco com o mouse em cima.
const TOP: usize = 2;

pub struct Basket<'a, Message> {
    on_hand: Box<dyn Fn(Hand) -> Message + 'a>,
    holding: bool,
    still: bool,
}

impl<'a, Message> Basket<'a, Message> {
    /// `holding`: há um jambo na mão. `still` faz ela aparecer pronta, sem subir.
    pub fn new(on_hand: impl Fn(Hand) -> Message + 'a, holding: bool, still: bool) -> Self {
        Self {
            on_hand: Box::new(on_hand),
            holding,
            still,
        }
    }
}

struct State {
    born: Instant,
    now: Instant,
    holding: bool,
    hovered: bool,
}

const RISE: f32 = 0.35;

impl State {
    /// Quanto já subiu, de 0 a 1.
    fn risen(&self) -> f32 {
        let secs = self.now.saturating_duration_since(self.born).as_secs_f32();
        part(secs, 0.0, RISE)
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Basket<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let now = Instant::now();
        tree::State::new(State {
            born: now,
            now,
            holding: false,
            hovered: false,
        })
    }

    fn diff(&self, tree: &mut Tree) {
        // Largado por outro motivo (Esc, uma janelinha que abriu): o botão do mouse pode já
        // ter sido solto sem ninguém aqui saber.
        let state: &mut State = tree.state.downcast_mut();
        state.holding &= self.holding;
    }

    fn size(&self) -> Size<Length> {
        Size::new(SIZE.width.into(), SIZE.height.into())
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, SIZE.width, SIZE.height)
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
        _: &Rectangle,
    ) {
        let state: &mut State = tree.state.downcast_mut();
        let over = cursor.is_over(layout.bounds());
        let mut tell = |hand| {
            shell.publish((self.on_hand)(hand));
            shell.capture_event();
        };
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(at) = cursor.position().filter(|_| over) {
                    state.holding = true;
                    tell(Hand::Grab(at));
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if state.holding => {
                tell(Hand::Move(*position));
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.holding => {
                state.holding = false;
                if let Some(at) = cursor.land().position() {
                    tell(Hand::Release(at, over));
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                state.now = *now;
                state.hovered = over;
                if !self.still && state.risen() < 1.0 {
                    shell.request_redraw();
                }
            }
            _ => {}
        }
        if state.hovered != over {
            shell.request_redraw();
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &iced::Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<State>().holding {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state: &State = tree.state.downcast_ref();
        let bounds = layout.bounds();
        let Some(clip) = bounds.expand(16.0).intersection(viewport) else {
            return;
        };
        let risen = if self.still { 1.0 } else { state.risen() };
        let down = 60.0 * (1.0 - Curve(0.2, 1.4, 0.5, 1.0).at(risen));
        let over = cursor.is_over(bounds);
        renderer.with_layer(clip, |renderer| {
            renderer.with_translation(Vector::new(0.0, down), |renderer| {
                for (i, (x, y, turn, size)) in PILE.into_iter().enumerate() {
                    let up = if over && i == TOP { 5.0 } else { 0.0 };
                    let mut sprite = Sprite::picture(Picture::Jambo);
                    sprite.opacity = risen;
                    sprite.turn = turn.to_radians();
                    let corner =
                        Point::new(bounds.x + x * bounds.width - size / 2.0, bounds.y + y - up);
                    sprite.draw(renderer, Rectangle::new(corner, Size::new(size, size)));
                }
                let mut wicker = Sprite::picture(Picture::Wicker);
                wicker.opacity = risen;
                let corner = Point::new(bounds.x + 6.0, bounds.y + 32.0);
                wicker.draw(renderer, Rectangle::new(corner, Size::new(120.0, 56.0)));
            });
        });
    }
}

impl<'a, Message: 'a> From<Basket<'a, Message>> for Element<'a, Message> {
    fn from(basket: Basket<'a, Message>) -> Self {
        Element::new(basket)
    }
}
