//! O jambo do logo, que balança quando o mouse chega.

use std::time::Instant;

use iced::{
    advanced::{
        layout, mouse, renderer,
        widget::{tree, Tree, Widget},
        Clipboard, Layout, Shell,
    },
    window, Element, Event, Length, Rectangle, Size, Theme,
};

use crate::{
    art::Picture,
    gpu::sprites::Sprite,
    motion::{part, EASE_IN_OUT},
};

pub struct Wiggle {
    size: f32,
    still: bool,
}

impl Wiggle {
    pub fn new(size: f32, still: bool) -> Self {
        Self { size, still }
    }
}

#[derive(Default)]
struct State {
    over: bool,
    since: Option<Instant>,
    turn: f32,
}

const LASTS: f32 = 0.5;

/// Em graus, `secs` depois de o mouse chegar. `None` quando acabou.
fn swing(secs: f32) -> Option<f32> {
    const STOPS: [(f32, f32); 5] = [
        (0.0, 0.0),
        (0.25, -16.0),
        (0.6, 13.0),
        (0.85, -6.0),
        (1.0, 0.0),
    ];
    let at = secs / LASTS;
    let next = STOPS.iter().position(|(t, _)| *t > at)?;
    let (from, to) = (STOPS[next.checked_sub(1)?], STOPS[next]);
    let done = EASE_IN_OUT.at(part(at, from.0, to.0 - from.0));
    Some(from.1 + (to.1 - from.1) * done)
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Wiggle {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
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
        cursor: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let state: &mut State = tree.state.downcast_mut();
        let over = cursor.is_over(layout.bounds().expand(4.0));
        if over != state.over {
            state.over = over;
            if over && !self.still {
                state.since = Some(Instant::now());
                shell.request_redraw();
            }
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let turn = state
                .since
                .and_then(|since| swing(now.saturating_duration_since(since).as_secs_f32()));
            state.turn = turn.unwrap_or(0.0);
            if turn.is_some() {
                shell.request_redraw();
            } else {
                state.since = None;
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
        let mut sprite = Sprite::picture(Picture::Jambo);
        sprite.turn = tree.state.downcast_ref::<State>().turn.to_radians();
        sprite.draw(renderer, layout.bounds());
    }
}

impl<'a, Message: 'a> From<Wiggle> for Element<'a, Message> {
    fn from(wiggle: Wiggle) -> Self {
        Element::new(wiggle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balanca_e_para() {
        assert_eq!(swing(0.0), Some(0.0));
        assert!((swing(0.125).unwrap() + 16.0).abs() < 0.01);
        assert_eq!(swing(0.5), None);
    }
}
