//! A barra do teste do microfone: o nível da voz, e onde o corte de sons baixos corta.

use iced::{
    advanced::{
        layout, mouse, renderer,
        widget::{Tree, Widget},
        Layout,
    },
    Element, Length, Rectangle, Shadow, Size, Theme,
};

use super::quad;
use crate::theme::{border, BG, CLEAR, FAINT, LEAF, LINE, PILL, PINK};

/// De 0 a 100.
pub struct Meter {
    pub level: f32,
    /// O som de agora não passa do corte.
    pub cut: bool,
    pub mark: Option<f32>,
}

const HEIGHT: f32 = 12.0;
/// Quanto o risco passa da barra, em cima e embaixo.
const OVER: f32 = 3.0;

impl<Message> Widget<Message, Theme, iced::Renderer> for Meter {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, HEIGHT + OVER * 2.0)
    }

    fn draw(
        &self,
        _: &Tree,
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
        let bar = Rectangle {
            y: bounds.y + OVER,
            height: HEIGHT,
            ..bounds
        };
        let none = Shadow::default();
        quad(renderer, bar, border(LINE, 1.0, PILL), none, BG);
        let room = bar.width - 2.0;
        let fill = Rectangle {
            x: bar.x + 1.0,
            y: bar.y + 1.0,
            width: room * self.level / 100.0,
            height: HEIGHT - 2.0,
        };
        let color = if self.cut { FAINT } else { LEAF };
        quad(renderer, fill, border(CLEAR, 0.0, PILL), none, color);
        if let Some(mark) = self.mark {
            let mark = Rectangle {
                x: bar.x + room * mark / 100.0,
                width: 2.0,
                ..bounds
            };
            quad(renderer, mark, border(CLEAR, 0.0, 0.0), none, PINK);
        }
    }
}

impl<'a, Message: 'a> From<Meter> for Element<'a, Message> {
    fn from(meter: Meter) -> Self {
        Element::new(meter)
    }
}
