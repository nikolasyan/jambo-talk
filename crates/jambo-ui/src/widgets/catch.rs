//! Fica com a próxima tecla, ou botão lateral do mouse, enquanto a pessoa escolhe a do
//! apertar pra falar.

use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        widget::{tree, Operation, Tree, Widget},
        Clipboard, Layout, Shell,
    },
    keyboard::{self, key::Named, Key},
    Element, Event, Length, Rectangle, Size, Theme, Vector,
};

use crate::keys::{self, Refused};

pub struct Catch<'a, Message> {
    content: Element<'a, Message>,
    on: bool,
    on_key: Box<dyn Fn(Result<String, Refused>) -> Message + 'a>,
}

impl<'a, Message> Catch<'a, Message> {
    pub fn new(
        content: impl Into<Element<'a, Message>>,
        on: bool,
        on_key: impl Fn(Result<String, Refused>) -> Message + 'a,
    ) -> Self {
        Self {
            content: content.into(),
            on,
            on_key: Box::new(on_key),
        }
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Catch<'_, Message> {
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
        let content = self.content.as_widget_mut();
        content.operate(tree, layout, renderer, operation);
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
        if self.on {
            let key = match event {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key,
                    physical_key,
                    modifiers,
                    repeat: false,
                    ..
                }) => match key {
                    // Cancela: quem cuida é a `Ui`.
                    Key::Named(Named::Escape) => None,
                    _ => keys::shortcut(*physical_key, *modifiers),
                },
                Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                    keys::mouse_shortcut(*button).map(Ok)
                }
                _ => None,
            };
            if let Some(key) = key {
                shell.publish((self.on_key)(key));
                shell.capture_event();
                return;
            }
            if matches!(event, Event::Keyboard(_)) {
                shell.capture_event();
                return;
            }
        }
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
        let content = self.content.as_widget_mut();
        content.overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Catch<'a, Message>> for Element<'a, Message> {
    fn from(catch: Catch<'a, Message>) -> Self {
        Element::new(catch)
    }
}
