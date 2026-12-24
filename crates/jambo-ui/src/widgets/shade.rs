//! As janelinhas por cima da tela: `Shade` escurece e centraliza, `Shield` trava o que
//! ficou atrás.

use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        widget::{tree, Operation, Tree, Widget},
        Clipboard, Layout, Shell,
    },
    window, Element, Event, Length, Rectangle, Shadow, Size, Theme, Vector,
};

use super::quad;
use crate::theme::SHADE;

/// O fundo escuro com a janelinha no meio. Clicar no escuro manda `on_close`.
pub struct Shade<'a, Message> {
    panel: Element<'a, Message>,
    on_close: Message,
}

impl<'a, Message> Shade<'a, Message> {
    pub fn new(panel: impl Into<Element<'a, Message>>, on_close: Message) -> Self {
        Self {
            panel: panel.into(),
            on_close,
        }
    }
}

/// O aperto do mouse começou no escuro. Selecionar um texto e soltar fora não é pedir pra
/// fechar.
#[derive(Default)]
struct Armed(bool);

/// Entre a janelinha e a borda da janela.
const SIDE: f32 = 16.0;
const TOP: f32 = 24.0;

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for Shade<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Armed>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Armed::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.panel)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.panel));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let window = limits.max();
        let room = Size::new(window.width - SIDE * 2.0, window.height - TOP * 2.0);
        let limits = layout::Limits::new(Size::ZERO, room);
        let panel = self.panel.as_widget_mut();
        let node = panel.layout(&mut tree.children[0], renderer, &limits);
        let size = node.size();
        let x = ((window.width - size.width) / 2.0).round();
        let y = ((window.height - size.height) / 2.0).round();
        layout::Node::with_children(window, vec![node.move_to((x, y))])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(panel) = layout.children().next() {
            let widget = self.panel.as_widget_mut();
            widget.operate(&mut tree.children[0], panel, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Some(panel) = layout.children().next() else {
            return;
        };
        self.panel.as_widget_mut().update(
            &mut tree.children[0],
            event,
            panel,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let armed: &mut Armed = tree.state.downcast_mut();
        let outside = cursor.is_over(layout.bounds()) && !cursor.is_over(panel.bounds());
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                armed.0 = outside && *button == mouse::Button::Left;
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if std::mem::take(&mut armed.0) && outside && !shell.is_event_captured() =>
            {
                shell.publish(self.on_close.clone());
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let inner = layout.children().next().map(|panel| {
            let widget = self.panel.as_widget();
            widget.mouse_interaction(&tree.children[0], panel, cursor, viewport, renderer)
        });
        match inner {
            Some(inner) if inner != mouse::Interaction::None => inner,
            _ => mouse::Interaction::Idle,
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let plain = iced::Border::default();
        quad(renderer, bounds, plain, Shadow::default(), SHADE);
        if let Some(panel) = layout.children().next() {
            self.panel.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                panel,
                cursor,
                viewport,
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.panel.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next()?,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: Clone + 'a> From<Shade<'a, Message>> for Element<'a, Message> {
    fn from(shade: Shade<'a, Message>) -> Self {
        Element::new(shade)
    }
}

/// A tela de trás de uma janelinha. Travada, continua se desenhando, mas não recebe mouse,
/// teclado nem foco.
pub struct Shield<'a, Message> {
    content: Element<'a, Message>,
    locked: bool,
}

impl<'a, Message> Shield<'a, Message> {
    pub fn new(content: impl Into<Element<'a, Message>>, locked: bool) -> Self {
        Self {
            content: content.into(),
            locked,
        }
    }
}

/// Soltar o botão passa: senão quem estava apertado ficaria preso.
fn passes(event: &Event) -> bool {
    matches!(
        event,
        Event::Window(window::Event::RedrawRequested(_))
            | Event::Mouse(mouse::Event::ButtonReleased(_))
    )
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Shield<'_, Message> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if !self.locked {
            let content = self.content.as_widget_mut();
            content.operate(tree, layout, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let cursor = if self.locked {
            if !passes(event) {
                return;
            }
            mouse::Cursor::Unavailable
        } else {
            cursor
        };
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if self.locked {
            return mouse::Interaction::None;
        }
        let content = self.content.as_widget();
        content.mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let cursor = if self.locked {
            mouse::Cursor::Unavailable
        } else {
            cursor
        };
        let content = self.content.as_widget();
        content.draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        if self.locked {
            return None;
        }
        let content = self.content.as_widget_mut();
        content.overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Shield<'a, Message>> for Element<'a, Message> {
    fn from(shield: Shield<'a, Message>) -> Self {
        Element::new(shield)
    }
}
