//! Um controle deslizante, com o mouse e com o teclado: setas, Page Up, Page Down, Home e
//! End.

use iced::{
    advanced::{
        layout, mouse, renderer,
        widget::{tree, Operation, Tree, Widget},
        Clipboard, Layout, Shell,
    },
    keyboard::{self, key::Named, Key},
    Element, Event, Length, Rectangle, Shadow, Size, Theme,
};

use super::{disc, focus::Focus, quad, ring};
use crate::theme::{border, hex, CLEAR, JAMBO, PILL};

const THUMB: f32 = 8.0;
const TRACK: f32 = 6.0;

pub struct Range<'a, Message> {
    from: f32,
    to: f32,
    step: f32,
    value: f32,
    width: Length,
    on_change: Box<dyn Fn(f32) -> Message + 'a>,
    /// Antes da primeira mudança de cada vez que a pessoa pega no controle.
    on_grab: Option<Message>,
}

impl<'a, Message> Range<'a, Message> {
    pub fn new(
        (from, to): (f32, f32),
        step: f32,
        value: f32,
        on_change: impl Fn(f32) -> Message + 'a,
    ) -> Self {
        Self {
            from,
            to,
            step,
            value: value.clamp(from, to),
            width: Length::Fill,
            on_change: Box::new(on_change),
            on_grab: None,
        }
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub fn on_grab(mut self, message: Message) -> Self {
        self.on_grab = Some(message);
        self
    }

    fn snap(&self, value: f32) -> f32 {
        let steps = ((value - self.from) / self.step).round();
        (self.from + steps * self.step).clamp(self.from, self.to)
    }

    fn at(&self, x: f32, bounds: Rectangle) -> f32 {
        let part = (x - bounds.x - THUMB) / (bounds.width - THUMB * 2.0).max(1.0);
        self.snap(self.from + part.clamp(0.0, 1.0) * (self.to - self.from))
    }

    /// Pra onde esta tecla leva.
    fn key(&self, key: &Key) -> Option<f32> {
        let far = ((self.to - self.from) / 10.0).max(self.step);
        let to = match key {
            Key::Named(Named::ArrowLeft | Named::ArrowDown) => self.value - self.step,
            Key::Named(Named::ArrowRight | Named::ArrowUp) => self.value + self.step,
            Key::Named(Named::PageDown) => self.value - far,
            Key::Named(Named::PageUp) => self.value + far,
            Key::Named(Named::Home) => self.from,
            Key::Named(Named::End) => self.to,
            _ => return None,
        };
        Some(self.snap(to))
    }
}

#[derive(Default)]
struct State {
    focus: Focus,
    dragging: bool,
    /// Já avisou que a pessoa pegou nele, desde que ganhou o foco.
    grabbed: bool,
}

impl<Message: Clone> Range<'_, Message> {
    fn change(&mut self, to: f32, state: &mut State, shell: &mut Shell<'_, Message>) {
        if !std::mem::replace(&mut state.grabbed, true) {
            if let Some(message) = &self.on_grab {
                shell.publish(message.clone());
            }
        }
        if (to - self.value).abs() > f32::EPSILON {
            self.value = to;
            shell.publish((self.on_change)(to));
        }
        shell.request_redraw();
    }
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for Range<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Shrink)
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.width, THUMB * 2.0)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let state: &mut State = tree.state.downcast_mut();
        operation.focusable(None, layout.bounds(), &mut state.focus);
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
        let bounds = layout.bounds();
        if !state.focus.on {
            state.grabbed = false;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(at) = cursor.position_over(bounds.expand(4.0)) {
                    (state.dragging, state.grabbed) = (true, false);
                    state.focus = Focus::by_mouse();
                    self.change(self.at(at.x, bounds), state, shell);
                    shell.capture_event();
                } else if state.focus.on {
                    state.focus = Focus::default();
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.dragging = false;
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.dragging => {
                // Fora da janela a posição continua vindo enquanto o botão está apertado.
                if let Some(at) = cursor.land().position() {
                    self.change(self.at(at.x, bounds), state, shell);
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) if state.focus.on => {
                if let Some(to) = self.key(key) {
                    self.change(to, state, shell);
                    shell.capture_event();
                }
            }
            _ => {}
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
        let state: &State = tree.state.downcast_ref();
        if state.dragging {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds().expand(4.0)) {
            mouse::Interaction::Pointer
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
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if !bounds.intersects(viewport) {
            return;
        }
        let state: &State = tree.state.downcast_ref();
        let part = (self.value - self.from) / (self.to - self.from).max(f32::EPSILON);
        let x = bounds.x + THUMB + part * (bounds.width - THUMB * 2.0).max(0.0);
        let track = Rectangle {
            y: bounds.center_y() - TRACK / 2.0,
            height: TRACK,
            ..bounds
        };
        let mut bar = |bounds, color| {
            let round = border(CLEAR, 0.0, PILL);
            quad(renderer, bounds, round, Shadow::default(), color);
        };
        bar(track, hex(0x4a363e));
        let filled = Rectangle {
            width: x - bounds.x,
            ..track
        };
        bar(filled, JAMBO);
        disc(renderer, x, bounds.center_y(), THUMB, JAMBO);
        if state.focus.ring {
            ring(renderer, bounds, PILL.into());
        }
    }
}

impl<'a, Message: Clone + 'a> From<Range<'a, Message>> for Element<'a, Message> {
    fn from(range: Range<'a, Message>) -> Self {
        Element::new(range)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(value: f32) -> Range<'static, f32> {
        Range::new((0.0, 400.0), 5.0, value, |v| v)
    }

    #[test]
    fn o_mouse_vai_de_ponta_a_ponta_no_passo_certo() {
        let bounds = Rectangle::new((10.0, 0.0).into(), (116.0, 16.0).into());
        let at = |x| volume(100.0).at(x, bounds);
        assert_eq!(
            [at(-50.0), at(18.0), at(118.0), at(900.0)],
            [0.0, 0.0, 400.0, 400.0]
        );
        assert_eq!(at(68.0), 200.0);
        assert_eq!(at(68.9), 205.0);
    }

    #[test]
    fn o_teclado_anda_de_passo_em_passo_e_para_nas_pontas() {
        let go = |from, key| volume(from).key(&Key::Named(key));
        assert_eq!(go(100.0, Named::ArrowRight), Some(105.0));
        assert_eq!(go(100.0, Named::ArrowDown), Some(95.0));
        assert_eq!(go(0.0, Named::ArrowLeft), Some(0.0));
        assert_eq!(go(390.0, Named::PageUp), Some(400.0));
        assert_eq!(go(390.0, Named::Home), Some(0.0));
        assert_eq!(go(100.0, Named::Tab), None);
    }

    #[test]
    fn valor_fora_dos_limites_nao_sai_da_barra() {
        assert_eq!(volume(9000.0).value, 400.0);
        assert_eq!(volume(-3.0).value, 0.0);
    }
}
