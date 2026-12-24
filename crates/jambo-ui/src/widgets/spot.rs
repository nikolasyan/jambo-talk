//! O lugar de um quadro na tela, pra quem precisa saber onde ele está: os jambos.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Instant,
};

use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        widget::{Operation, Tree, Widget},
        Clipboard, Layout, Renderer as _, Shell,
    },
    window, Element, Event, Length, Rectangle, Size, Theme, Vector,
};

#[derive(Debug, Clone, Copy)]
struct At {
    bounds: Rectangle,
    /// O pedaço que dá pra ver. `None` se rolou pra fora da vista.
    seen: Option<Rectangle>,
}

/// Onde cada coisa está, como foi desenhada da última vez. O texto diz qual é.
#[derive(Debug, Clone, Default)]
pub struct Places(Arc<Mutex<BTreeMap<String, At>>>);

impl Places {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, At>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// O lugar, mesmo de quem rolou pra fora da vista.
    pub fn get(&self, key: &str) -> Option<Rectangle> {
        self.lock().get(key).map(|at| at.bounds)
    }

    /// O pedaço à vista.
    pub fn seen(&self, key: &str) -> Option<Rectangle> {
        self.lock().get(key)?.seen
    }

    pub fn set(&self, key: &str, bounds: Rectangle) {
        self.put(key, bounds, Some(bounds));
    }

    fn put(&self, key: &str, bounds: Rectangle, seen: Option<Rectangle>) {
        self.lock().insert(key.to_owned(), At { bounds, seen });
    }

    /// Vai desenhar de novo os que começam assim: até lá, nenhum está à vista.
    fn hide(&self, prefix: &str) {
        let mut all = self.lock();
        let ours = all.iter_mut().filter(|(key, _)| key.starts_with(prefix));
        ours.for_each(|(_, at)| at.seen = None);
    }

    /// O que se vê neste ponto, entre os que começam assim.
    pub fn at(&self, point: iced::Point, prefix: &str) -> Option<(String, Rectangle)> {
        let all = self.lock();
        let mut inside = all.iter().filter(|(key, at)| {
            key.starts_with(prefix) && at.seen.is_some_and(|seen| seen.contains(point))
        });
        inside.next().map(|(key, at)| (key.clone(), at.bounds))
    }

    /// Esquece quem não está mais na tela.
    pub fn keep(&self, stays: impl Fn(&str) -> bool) {
        self.lock().retain(|key, _| stays(key));
    }
}

/// Anota em `places` onde o conteúdo está. Com `shake`, treme desde essa hora.
pub struct Spot<'a, Message> {
    content: Element<'a, Message>,
    key: String,
    places: Places,
    shake: Option<Instant>,
    /// O nome da lista que rola em volta dele.
    list: Option<&'static str>,
    /// O começo do nome dos que ficam dentro dele.
    around: Option<&'static str>,
}

impl<'a, Message> Spot<'a, Message> {
    pub fn new(
        content: impl Into<Element<'a, Message>>,
        key: String,
        places: Places,
        shake: Option<Instant>,
    ) -> Self {
        Self {
            content: content.into(),
            key,
            places,
            shake,
            list: None,
            around: None,
        }
    }

    /// Tem dentro dele os que começam assim. O `iced` nem desenha quem rolou pra fora da
    /// vista, então é por aqui que se sabe quem ficou de fora.
    pub fn around(mut self, prefix: &'static str) -> Self {
        self.around = Some(prefix);
        self
    }

    /// Fica dentro de uma lista que rola, também anotada em `places` com este nome.
    pub fn within(mut self, list: &'static str) -> Self {
        self.list = Some(list);
        self
    }
}

const SHAKE_MS: f32 = 260.0;

/// Quanto pro lado, depois de tantos ms. `None` quando acabou.
fn shaken(ms: f32) -> Option<f32> {
    const STOPS: [f32; 5] = [0.0, -5.0, 4.0, -2.0, 0.0];
    let at = ms / SHAKE_MS * 4.0;
    let from = at as usize;
    (from < 4).then(|| STOPS[from] + (STOPS[from + 1] - STOPS[from]) * at.fract())
}

impl<Message> Spot<'_, Message> {
    fn offset(&self) -> Option<f32> {
        shaken(self.shake?.elapsed().as_secs_f32() * 1000.0)
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Spot<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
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
        let content = self.content.as_widget_mut();
        content.layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout, renderer, operation);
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
        if matches!(event, Event::Window(window::Event::RedrawRequested(_)))
            && self.offset().is_some()
        {
            shell.request_redraw();
        }
        self.content.as_widget_mut().update(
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
        let content = self.content.as_widget();
        content.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        // Dentro de uma lista, `viewport` é o pedaço dela à vista, na medida do conteúdo.
        let mut window = layout.bounds();
        let mut seen = Some(window);
        if let Some(list) = self.list.and_then(|list| self.places.get(list)) {
            window.x += list.x - viewport.x;
            window.y += list.y - viewport.y;
            seen = window.intersection(&list);
        }
        self.places.put(&self.key, window, seen);
        if let Some(prefix) = self.around {
            self.places.hide(prefix);
        }
        let content = self.content.as_widget();
        let tree = &tree.children[0];
        match self.offset() {
            Some(x) => renderer.with_translation(Vector::new(x, 0.0), |renderer| {
                content.draw(tree, renderer, theme, style, layout, cursor, viewport);
            }),
            None => content.draw(tree, renderer, theme, style, layout, cursor, viewport),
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
        let content = self.content.as_widget_mut();
        content.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Spot<'a, Message>> for Element<'a, Message> {
    fn from(spot: Spot<'a, Message>) -> Self {
        Element::new(spot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_tremor_vai_volta_e_para() {
        assert_eq!(shaken(0.0), Some(0.0));
        assert_eq!(shaken(65.0), Some(-5.0));
        assert_eq!(shaken(130.0), Some(4.0));
        assert_eq!(shaken(260.0), None);
        assert_eq!(shaken(1e9), None);
    }
}
