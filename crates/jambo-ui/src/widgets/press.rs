//! Tudo o que se clica: botões, linhas de lista, quadros. Diferente do botão do iced, este
//! recebe o foco do teclado, responde ao Enter e ao Espaço, e sabe do clique duplo e do
//! botão direito.

use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        widget::{tree, Id, Operation, Tree, Widget},
        Clipboard, Layout, Shell,
    },
    border::Radius,
    keyboard::{self, key::Named, Key},
    window, Alignment, Color, Element, Event, Length, Padding, Point, Rectangle, Shadow, Size,
    Theme, Vector,
};

use super::{focus::Focus, quad, ring};
use crate::theme::{border, fade, CLEAR};

/// As cores de um botão.
#[derive(Debug, Clone, Copy)]
pub struct Face {
    pub fill: Color,
    /// Com o mouse em cima. Sem isto, não muda.
    pub hover: Option<Color>,
    pub line: Option<Color>,
    /// Sem isto, a cor de quem está em volta.
    pub text: Option<Color>,
    pub hover_text: Option<Color>,
    pub radius: Radius,
    /// Quanto sobra da cor quando não dá pra clicar.
    pub off: f32,
}

impl Face {
    pub fn new(fill: Color, radius: impl Into<Radius>) -> Self {
        Self {
            fill,
            hover: None,
            line: None,
            text: None,
            hover_text: None,
            radius: radius.into(),
            off: 0.55,
        }
    }

    /// Sem fundo.
    pub fn bare(radius: impl Into<Radius>) -> Self {
        Self::new(CLEAR, radius)
    }

    pub fn hover(mut self, color: Color) -> Self {
        self.hover = Some(color);
        self
    }

    pub fn line(mut self, color: Color) -> Self {
        self.line = Some(color);
        self
    }

    pub fn text(mut self, color: Color) -> Self {
        self.text = Some(color);
        self
    }

    pub fn hover_text(mut self, color: Color) -> Self {
        self.hover_text = Some(color);
        self
    }

    pub fn off(mut self, part: f32) -> Self {
        self.off = part;
        self
    }
}

type OnRight<'a, Message> = Box<dyn Fn(Point) -> Message + 'a>;
type OnArrow<'a, Message> = Box<dyn Fn(i32) -> Option<Message> + 'a>;

pub struct Press<'a, Message> {
    content: Element<'a, Message>,
    face: Face,
    width: Length,
    height: Length,
    padding: Padding,
    align: (Alignment, Alignment),
    border: f32,
    on_press: Option<Message>,
    on_double: Option<Message>,
    on_right: Option<OnRight<'a, Message>>,
    on_arrow: Option<OnArrow<'a, Message>>,
    id: Option<Id>,
}

impl<'a, Message> Press<'a, Message> {
    pub fn new(content: impl Into<Element<'a, Message>>, face: Face) -> Self {
        Self {
            content: content.into(),
            face,
            width: Length::Shrink,
            height: Length::Shrink,
            padding: Padding::ZERO,
            align: (Alignment::Center, Alignment::Center),
            border: 1.0,
            on_press: None,
            on_double: None,
            on_right: None,
            on_arrow: None,
            id: None,
        }
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    /// O conteúdo começa na esquerda, e não no meio.
    pub fn left(mut self) -> Self {
        self.align.0 = Alignment::Start;
        self
    }

    pub fn border(mut self, width: f32) -> Self {
        self.border = width;
        self
    }

    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    /// Sem isto, fica apagado e não faz nada.
    pub fn on_press(mut self, message: impl Into<Option<Message>>) -> Self {
        self.on_press = message.into();
        self
    }

    pub fn on_double(mut self, message: Message) -> Self {
        self.on_double = Some(message);
        self
    }

    /// O botão direito, a tecla de menu ou Shift+F10. O ponto vem na medida de quem está em
    /// volta: dentro de uma lista rolada, não é o da janela ([`super::focus::locate`]).
    pub fn on_right(mut self, message: impl Fn(Point) -> Message + 'a) -> Self {
        self.on_right = Some(Box::new(message));
        self
    }

    /// Setas do teclado com o foco aqui: -1 pra cima ou esquerda, 1 pra baixo ou direita.
    pub fn on_arrow(mut self, message: impl Fn(i32) -> Option<Message> + 'a) -> Self {
        self.on_arrow = Some(Box::new(message));
        self
    }
}

impl<Message> Press<'_, Message> {
    fn takes_focus(&self) -> bool {
        self.on_press.is_some() || self.on_right.is_some()
    }
}

#[derive(Default)]
struct State {
    focus: Focus,
    pressed: bool,
    hovered: bool,
    last: Option<mouse::Click>,
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for Press<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let (x, y) = self.align;
        let content = &mut self.content;
        layout::positioned(
            limits,
            self.width,
            self.height,
            self.padding,
            |limits| {
                content
                    .as_widget_mut()
                    .layout(&mut tree.children[0], renderer, &limits.loose())
            },
            |content, size| content.align(x, y, size),
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.takes_focus() {
            let state: &mut State = tree.state.downcast_mut();
            operation.focusable(self.id.as_ref(), layout.bounds(), &mut state.focus);
        }
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            if let Some(content) = layout.children().next() {
                self.content.as_widget_mut().operate(
                    &mut tree.children[0],
                    content,
                    renderer,
                    operation,
                );
            }
        });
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
        if let Some(content) = layout.children().next() {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                content,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        if shell.is_event_captured() {
            return;
        }
        let state: &mut State = tree.state.downcast_mut();
        let over = cursor.is_over(layout.bounds());
        state.pressed &= self.on_press.is_some();
        if !self.takes_focus() {
            // Apagou com o foco nele: não fica preso num botão que não responde.
            state.focus = Focus::default();
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                if !over {
                    if state.focus.on {
                        state.focus = Focus::default();
                        shell.request_redraw();
                    }
                    return;
                }
                match button {
                    mouse::Button::Left if self.on_press.is_some() => {
                        state.pressed = true;
                        state.focus = Focus::by_mouse();
                        shell.capture_event();
                        shell.request_redraw();
                    }
                    mouse::Button::Right => {
                        if let Some((on_right, at)) = self.on_right.as_ref().zip(cursor.position())
                        {
                            state.focus = Focus::by_mouse();
                            shell.publish(on_right(at));
                            shell.capture_event();
                        }
                    }
                    _ => {}
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if !std::mem::take(&mut state.pressed) {
                    return;
                }
                shell.request_redraw();
                let Some((message, at)) = self.on_press.as_ref().zip(cursor.position()) else {
                    return;
                };
                if over {
                    shell.publish(message.clone());
                    let click = mouse::Click::new(at, mouse::Button::Left, state.last);
                    if click.kind() == mouse::click::Kind::Double {
                        if let Some(message) = &self.on_double {
                            shell.publish(message.clone());
                        }
                    }
                    state.last = Some(click);
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                repeat,
                modifiers,
                ..
            }) if state.focus.on => {
                let menu = || {
                    let on_right = self.on_right.as_ref()?;
                    Some(on_right(layout.bounds().center()))
                };
                let arrow = match key {
                    Key::Named(Named::Enter | Named::Space) => {
                        // Sem o que apertar, faz a única coisa que tem pra fazer.
                        let message = self.on_press.clone().or_else(menu);
                        if let Some(message) = message.filter(|_| !repeat) {
                            shell.publish(message);
                        }
                        shell.capture_event();
                        return;
                    }
                    Key::Named(Named::ContextMenu | Named::F10)
                        if *key == Key::Named(Named::ContextMenu) || modifiers.shift() =>
                    {
                        if let Some(message) = menu().filter(|_| !repeat) {
                            shell.publish(message);
                            shell.capture_event();
                        }
                        return;
                    }
                    Key::Named(Named::ArrowUp | Named::ArrowLeft) => -1,
                    Key::Named(Named::ArrowDown | Named::ArrowRight) => 1,
                    _ => return,
                };
                if let Some(on_arrow) = &self.on_arrow {
                    if let Some(message) = on_arrow(arrow) {
                        shell.publish(message);
                    }
                    shell.capture_event();
                }
            }
            Event::Window(window::Event::RedrawRequested(_)) => state.hovered = over,
            _ => {}
        }
        let changes = self.face.hover.is_some() || self.face.hover_text.is_some();
        if changes && over != state.hovered {
            shell.request_redraw();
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
        if !cursor.is_over(layout.bounds()) {
            return mouse::Interaction::None;
        }
        let inner = layout.children().next().map(|content| {
            self.content.as_widget().mouse_interaction(
                &tree.children[0],
                content,
                cursor,
                viewport,
                renderer,
            )
        });
        match inner {
            Some(inner) if inner != mouse::Interaction::None => inner,
            _ if self.on_press.is_some() => mouse::Interaction::Pointer,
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
        if !bounds.expand(4.0).intersects(viewport) {
            return;
        }
        let state: &State = tree.state.downcast_ref();
        let face = &self.face;
        let on = self.on_press.is_some();
        let over = on && cursor.is_over(bounds);
        let part = if on { 1.0 } else { face.off };
        let pick = |plain: Option<Color>, hover: Option<Color>| hover.filter(|_| over).or(plain);
        let fill = pick(Some(face.fill), face.hover).unwrap_or(CLEAR);
        let line = face.line.unwrap_or(CLEAR);
        let width = if face.line.is_some() {
            self.border
        } else {
            0.0
        };
        if fill.a > 0.0 || width > 0.0 {
            quad(
                renderer,
                bounds,
                border(fade(line, part), width, face.radius),
                Shadow::default(),
                fade(fill, part),
            );
        }
        if state.focus.ring {
            ring(renderer, bounds, face.radius);
        }
        let text = pick(face.text, face.hover_text).unwrap_or(style.text_color);
        let style = renderer::Style {
            text_color: fade(text, part),
        };
        if let Some(content) = layout.children().next() {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                &style,
                content,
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
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next()?,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: Clone + 'a> From<Press<'a, Message>> for Element<'a, Message> {
    fn from(press: Press<'a, Message>) -> Self {
        Element::new(press)
    }
}
