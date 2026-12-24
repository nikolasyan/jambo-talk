//! Uma linha de texto que termina em "…" quando não cabe. O iced desta versão só sabe
//! quebrar ou cortar no meio da letra.

use iced::{
    advanced::{
        layout, mouse, renderer,
        text::{self, Paragraph as _, Renderer as _},
        widget::{tree, Operation, Tree, Widget},
        Layout,
    },
    alignment, Color, Element, Font, Length, Pixels, Point, Rectangle, Size, Theme,
};
use unicode_segmentation::UnicodeSegmentation;

use super::quad;
use crate::theme;

type Paragraph = <iced::Renderer as text::Renderer>::Paragraph;

#[derive(Debug, Clone)]
pub struct Line {
    content: String,
    size: f32,
    font: Font,
    height: f32,
    color: Option<Color>,
    width: Length,
    underline: bool,
}

impl Line {
    pub fn new(content: impl Into<String>, size: f32) -> Self {
        let mut content: String = content.into();
        // Um nome com quebra de linha não pode virar duas.
        if content.contains(['\n', '\r', '\t']) {
            content = content.replace(['\n', '\r', '\t'], " ");
        }
        Self {
            content,
            size,
            font: theme::BODY,
            height: 1.45,
            color: None,
            width: Length::Shrink,
            underline: false,
        }
    }

    pub fn font(mut self, font: Font) -> Self {
        self.font = font;
        self
    }

    /// Altura da linha, em tamanhos da letra.
    pub fn line_height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub fn fill(mut self) -> Self {
        self.width = Length::Fill;
        self
    }

    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    fn paragraph(&self, content: &str) -> Paragraph {
        Paragraph::with_text(text::Text {
            content,
            bounds: Size::INFINITE,
            size: Pixels(self.size),
            line_height: text::LineHeight::Relative(self.height),
            font: self.font,
            align_x: text::Alignment::Default,
            align_y: alignment::Vertical::Top,
            shaping: text::Shaping::Auto,
            wrapping: text::Wrapping::None,
        })
    }
}

/// O maior começo de `content` que, com "…", cabe em `width`.
fn shorten(content: &str, width: f32, measure: impl Fn(&str) -> f32) -> String {
    let ends: Vec<usize> = content
        .grapheme_indices(true)
        .map(|(at, g)| at + g.len())
        .collect();
    let cut = |count: usize| {
        let end = count.checked_sub(1).map_or(0, |last| ends[last]);
        format!("{}…", content[..end].trim_end())
    };
    let (mut fits, mut too_many) = (0, ends.len());
    while fits + 1 < too_many {
        let middle = (fits + too_many) / 2;
        if measure(&cut(middle)) <= width {
            fits = middle;
        } else {
            too_many = middle;
        }
    }
    cut(fits)
}

#[derive(Default)]
struct State {
    /// De que texto, letra e largura saiu o que está guardado.
    from: Option<(String, Font, f32, f32)>,
    paragraph: Paragraph,
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Line {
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
        tree: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state: &mut State = tree.state.downcast_mut();
        let limits = limits.width(self.width);
        let room = limits.max().width;
        let from = (self.content.clone(), self.font, self.size, room);
        if state.from.as_ref() != Some(&from) {
            state.paragraph = self.paragraph(&self.content);
            // Uma folga: a soma das larguras arredonda diferente da medida.
            if state.paragraph.min_width() > room + 0.5 {
                let measure = |text: &str| self.paragraph(text).min_width();
                let short = shorten(&self.content, room, measure);
                state.paragraph = self.paragraph(&short);
            }
            state.from = Some(from);
        }
        let size = Size::new(
            state.paragraph.min_width().min(room),
            (self.size * self.height).ceil(),
        );
        layout::Node::new(limits.resolve(self.width, Length::Shrink, size))
    }

    fn operate(
        &mut self,
        _: &mut Tree,
        layout: Layout<'_>,
        _: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.text(None, layout.bounds(), &self.content);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state: &State = tree.state.downcast_ref();
        let color = self.color.unwrap_or(style.text_color);
        let bounds = layout.bounds();
        renderer.fill_paragraph(&state.paragraph, bounds.position(), color, *viewport);
        if self.underline {
            let line = Rectangle {
                x: bounds.x,
                y: bounds.y + bounds.height * 0.84,
                width: state.paragraph.min_width().min(bounds.width),
                height: 1.0,
            };
            quad(
                renderer,
                line,
                iced::Border::default(),
                iced::Shadow::default(),
                color,
            );
        }
    }
}

impl<'a, Message: 'a> From<Line> for Element<'a, Message> {
    fn from(line: Line) -> Self {
        Element::new(line)
    }
}

/// Letras afastadas, como nos rótulos em maiúsculas.
pub fn spaced<'a, Message: 'a>(
    content: &str,
    size: f32,
    font: Font,
    gap: f32,
) -> iced::widget::Row<'a, Message> {
    let letters = content.graphemes(true).map(|letter| {
        // Um espaço sozinho não tem largura medida.
        if letter == " " {
            return iced::widget::space().width(size * 0.26).into();
        }
        Line::new(letter, size).font(font).into()
    });
    iced::widget::row(letters.collect::<Vec<_>>()).spacing(gap)
}

/// Onde pôr um texto de uma linha pra ele ficar no meio de um espaço.
pub(super) fn centered(
    renderer: &mut iced::Renderer,
    content: String,
    font: Font,
    size: f32,
    color: Color,
    bounds: Rectangle,
) {
    renderer.fill_text(
        text::Text {
            content,
            // Com uma largura, o que se escreve da direita pra esquerda vai parar na borda
            // de lá, fora do corte.
            bounds: Size::INFINITE,
            size: Pixels(size),
            line_height: text::LineHeight::Relative(1.0),
            font,
            align_x: text::Alignment::Center,
            align_y: alignment::Vertical::Center,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        },
        Point::new(bounds.center_x(), bounds.center_y()),
        color,
        bounds,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texto_que_nao_cabe_termina_em_reticencias_sem_partir_emoji() {
        // Cada letra, ou emoji inteiro, mede 1.
        let measure = |text: &str| text.graphemes(true).count() as f32;
        assert_eq!(shorten("Fernanda", 5.0, measure), "Fern…");
        // O espaço antes das reticências sai.
        assert_eq!(shorten("Ana Paula", 5.0, measure), "Ana…");
        assert_eq!(shorten("👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦👩‍👩‍👧‍👦", 3.0, measure), "👩‍👩‍👧‍👦👩‍👩‍👧‍👦…");
        assert_eq!(shorten("Fernanda", 0.0, measure), "…");
        assert_eq!(shorten("", 0.0, measure), "…");
    }

    #[test]
    fn nome_com_quebra_de_linha_fica_numa_so() {
        assert_eq!(Line::new("Ana\nBia", 14.0).content, "Ana Bia");
    }
}
