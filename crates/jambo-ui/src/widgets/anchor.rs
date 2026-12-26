//! Um menu que abre junto de um botão, por cima de tudo e sem sair da janela.

use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        widget::{Id, Operation, Tree, Widget},
        Clipboard, Layout, Shell,
    },
    window, Element, Event, Length, Point, Rectangle, Size, Theme, Vector,
};

use super::focus::MENU;

/// Onde o menu abre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// Em cima do botão, no meio dele.
    Above,
    /// Embaixo, da largura dele. Sem espaço, em cima.
    Below,
    /// Com o canto neste ponto da janela.
    At(Point),
}

pub struct Anchor<'a, Message> {
    base: Element<'a, Message>,
    menu: Option<Element<'a, Message>>,
    place: Place,
    on_close: Message,
}

impl<'a, Message> Anchor<'a, Message> {
    /// Com `menu`, ele está aberto. Clicar fora, ou sair da janela, manda `on_close`.
    pub fn new(
        base: impl Into<Element<'a, Message>>,
        menu: Option<Element<'a, Message>>,
        place: Place,
        on_close: Message,
    ) -> Self {
        Self {
            base: base.into(),
            menu,
            place,
            on_close,
        }
    }

    fn all(&self) -> Vec<&Element<'a, Message>> {
        std::iter::once(&self.base).chain(&self.menu).collect()
    }
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for Anchor<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.all().into_iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.all());
    }

    fn size(&self) -> Size<Length> {
        self.base.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.base.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let base = self.base.as_widget_mut();
        base.layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let base = self.base.as_widget_mut();
        base.operate(&mut tree.children[0], layout, renderer, operation);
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
        self.base.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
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
        let base = self.base.as_widget();
        base.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        let base = self.base.as_widget();
        base.draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        let (base_tree, menu_tree) = tree.children.split_at_mut(1);
        if let Some((menu, tree)) = self.menu.as_mut().zip(menu_tree.first_mut()) {
            let bounds = layout.bounds() + translation;
            return Some(overlay::Element::new(Box::new(Menu {
                menu,
                tree,
                base: bounds,
                place: self.place,
                on_close: &self.on_close,
            })));
        }
        let base = self.base.as_widget_mut();
        base.overlay(&mut base_tree[0], layout, renderer, viewport, translation)
    }
}

impl<'a, Message: Clone + 'a> From<Anchor<'a, Message>> for Element<'a, Message> {
    fn from(anchor: Anchor<'a, Message>) -> Self {
        Element::new(anchor)
    }
}

struct Menu<'a, 'b, Message> {
    menu: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    base: Rectangle,
    place: Place,
    on_close: &'b Message,
}

const GAP: f32 = 8.0;
/// Entre o menu e a borda da janela.
const EDGE: f32 = 8.0;

/// O canto de um menu deste tamanho, sempre dentro da janela.
fn corner(place: Place, base: Rectangle, menu: Size, window: Size) -> Point {
    let below = base.y + base.height + GAP / 2.0;
    let (x, y) = match place {
        Place::Above => (
            base.center_x() - menu.width / 2.0,
            base.y - GAP - menu.height,
        ),
        Place::Below if below + menu.height > window.height - EDGE => {
            (base.x, base.y - GAP / 2.0 - menu.height)
        }
        Place::Below => (base.x, below),
        Place::At(point) => (point.x, point.y),
    };
    let fit = |at: f32, size: f32, room: f32| at.min(room - size - EDGE).max(EDGE);
    Point::new(
        fit(x, menu.width, window.width),
        fit(y, menu.height, window.height),
    )
}

impl<Message: Clone> overlay::Overlay<Message, Theme, iced::Renderer> for Menu<'_, '_, Message> {
    fn layout(&mut self, renderer: &iced::Renderer, window: Size) -> layout::Node {
        let mut max = Size::new(window.width - EDGE * 2.0, window.height - EDGE * 2.0);
        let mut min = Size::ZERO;
        if self.place == Place::Below {
            (min.width, max.width) = (self.base.width, self.base.width);
        }
        let limits = layout::Limits::new(min, max);
        let menu = self.menu.as_widget_mut();
        let node = menu.layout(self.tree, renderer, &limits);
        let at = corner(self.place, self.base, node.size(), window);
        node.move_to(at)
    }

    fn operate(
        &mut self,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(Some(&Id::new(MENU)), layout.bounds());
        operation.traverse(&mut |operation| {
            let menu = self.menu.as_widget_mut();
            menu.operate(self.tree, layout, renderer, operation);
        });
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        let bounds = layout.bounds();
        let menu = self.menu.as_widget_mut();
        menu.update(
            self.tree, event, layout, cursor, renderer, clipboard, shell, &bounds,
        );
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_)) if !cursor.is_over(bounds) => {
                shell.publish(self.on_close.clone());
                // No próprio botão, o clique só fecha: seguindo, ele abriria de novo.
                if !matches!(self.place, Place::At(_)) && cursor.is_over(self.base) {
                    shell.capture_event();
                }
            }
            // Um clique dentro do menu não passa pra tela de trás.
            Event::Mouse(mouse::Event::ButtonPressed(_)) => shell.capture_event(),
            Event::Window(window::Event::Unfocused | window::Event::Resized(_)) => {
                shell.publish(self.on_close.clone());
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let bounds = layout.bounds();
        let menu = self.menu.as_widget();
        let inner = menu.mouse_interaction(self.tree, layout, cursor, &bounds, renderer);
        if inner == mouse::Interaction::None && cursor.is_over(bounds) {
            return mouse::Interaction::Idle;
        }
        inner
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        // O menu não herda a cor apagada de onde o botão está.
        let style = renderer::Style {
            text_color: crate::theme::INK,
        };
        let bounds = layout.bounds();
        let menu = self.menu.as_widget();
        menu.draw(self.tree, renderer, theme, &style, layout, cursor, &bounds);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = Size::new(960.0, 560.0);

    fn at(place: Place, x: f32, y: f32) -> Point {
        let base = Rectangle::new((x, y).into(), (100.0, 40.0).into());
        corner(place, base, Size::new(260.0, 150.0), WINDOW)
    }

    #[test]
    fn o_menu_nunca_sai_da_janela() {
        assert_eq!(at(Place::Above, 400.0, 500.0), Point::new(320.0, 342.0));
        assert_eq!(at(Place::Above, 900.0, 500.0).x, 960.0 - 260.0 - 8.0);
        let corner = Place::At(Point::new(955.0, 555.0));
        assert_eq!(at(corner, 0.0, 0.0), Point::new(692.0, 402.0));
        assert_eq!(
            at(Place::At(Point::new(-5.0, 2.0)), 0.0, 0.0),
            Point::new(8.0, 8.0)
        );
    }

    #[test]
    fn a_lista_abre_pra_cima_se_nao_couber_embaixo() {
        assert_eq!(at(Place::Below, 50.0, 100.0), Point::new(50.0, 144.0));
        assert_eq!(at(Place::Below, 50.0, 400.0), Point::new(50.0, 246.0));
    }
}
