//! Uma lista que rola e um pé que não sai da tela. Pequena, a lista ocupa só o que precisa;
//! grande, fica com a altura que o pé deixa. A `column` do iced dá lugar na ordem, e o pé
//! ficaria sem nenhum.

use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        widget::{Operation, Tree, Widget},
        Clipboard, Layout, Shell,
    },
    Element, Event, Length, Rectangle, Size, Theme, Vector,
};

pub struct Footed<'a, Message> {
    /// A lista e o pé.
    parts: [Element<'a, Message>; 2],
}

impl<'a, Message> Footed<'a, Message> {
    pub fn new(
        list: impl Into<Element<'a, Message>>,
        foot: impl Into<Element<'a, Message>>,
    ) -> Self {
        Self {
            parts: [list.into(), foot.into()],
        }
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Footed<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let limits = limits.loose();
        let [list, foot] = &mut self.parts;
        let (trees, foots) = tree.children.split_at_mut(1);
        let foot = foot.as_widget_mut();
        let foot = foot.layout(&mut foots[0], renderer, &limits);
        let room = limits.shrink(Size::new(0.0, foot.size().height));
        let list = list.as_widget_mut();
        let list = list.layout(&mut trees[0], renderer, &room);
        let height = list.size().height;
        let size = Size::new(limits.max().width, height + foot.size().height);
        layout::Node::with_children(size, vec![list, foot.move_to((0.0, height))])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()) {
            let part = part.as_widget_mut();
            part.operate(tree, layout, renderer, operation);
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
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()) {
            part.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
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
        let parts = self.parts.iter().zip(&tree.children);
        let all = parts.zip(layout.children()).map(|((part, tree), layout)| {
            let part = part.as_widget();
            part.mouse_interaction(tree, layout, cursor, viewport, renderer)
        });
        all.max().unwrap_or_default()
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
        let parts = self.parts.iter().zip(&tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()) {
            let part = part.as_widget();
            part.draw(tree, renderer, theme, style, layout, cursor, viewport);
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
        overlay::from_children(
            &mut self.parts,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Footed<'a, Message>> for Element<'a, Message> {
    fn from(footed: Footed<'a, Message>) -> Self {
        Element::new(footed)
    }
}
