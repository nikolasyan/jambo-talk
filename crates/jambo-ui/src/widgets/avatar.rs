//! A foto de alguém ou a inicial, com o anel verde de quem fala e a bolinha de online.

use iced::{
    advanced::{
        layout, mouse, renderer,
        widget::{Tree, Widget},
        Layout, Renderer as _,
    },
    Color, Element, Length, Rectangle, Size, Theme,
};
use unicode_segmentation::UnicodeSegmentation;

use super::{disc, line::centered};
use crate::{
    gpu::sprites::{Photo, Source, Sprite},
    theme::{fade, FACES, FAINT, LEAF, SEMI, SIDE, WHITE},
};

pub struct Avatar {
    letter: String,
    color: Color,
    photo: Option<Photo>,
    size: f32,
    speaking: bool,
    online: Option<bool>,
    ground: Color,
    dim: bool,
    opacity: f32,
}

/// O rosto de uma pessoa: a foto, se já chegou, ou a inicial.
pub fn avatar(id: &str, name: &str, photo: Option<Photo>, size: f32) -> Avatar {
    Avatar {
        letter: initial(name),
        color: color_of(id),
        photo,
        size,
        speaking: false,
        online: None,
        ground: SIDE,
        dim: false,
        opacity: 1.0,
    }
}

impl Avatar {
    pub fn speaking(mut self, speaking: bool) -> Self {
        self.speaking = speaking;
        self
    }

    /// Mostra a bolinha.
    pub fn online(mut self, online: bool) -> Self {
        self.online = Some(online);
        self
    }

    /// A cor de trás, que separa o anel e a bolinha da foto.
    pub fn ground(mut self, ground: Color) -> Self {
        self.ground = ground;
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn dim(mut self, dim: bool) -> Self {
        self.dim = dim;
        self
    }
}

/// A primeira letra, maiúscula. Um emoji de várias partes conta como uma.
fn initial(name: &str) -> String {
    let first = name.trim().graphemes(true).next();
    first.map_or_else(|| "?".to_owned(), str::to_uppercase)
}

/// Sempre a mesma pra cada pessoa. A conta é a da v0.1.3, pra ninguém mudar de cor.
fn color_of(id: &str) -> Color {
    let hash = id.encode_utf16().fold(0_u32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(u32::from(unit))
    });
    FACES[hash as usize % FACES.len()]
}

/// Quase cinza e mais escuro, como quem está offline.
fn faded(color: Color) -> Color {
    let gray = 0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b;
    let part = |v: f32| (gray + (v - gray) * 0.3) * 0.7;
    Color::from_rgba(part(color.r), part(color.g), part(color.b), color.a)
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Avatar {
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
        if !bounds.expand(16.0).intersects(viewport) {
            return;
        }
        let (x, y, half) = (bounds.center_x(), bounds.center_y(), self.size / 2.0);
        if self.speaking {
            let ring = (self.size / 16.0).round().max(2.0);
            disc(renderer, x, y, half + ring * 2.0, LEAF);
            disc(renderer, x, y, half + ring, self.ground);
        }
        if let Some(photo) = &self.photo {
            let mut sprite = Sprite::new(Source::Photo(photo.clone()));
            (sprite.round, sprite.dim) = (true, self.dim);
            sprite.opacity = self.opacity;
            sprite.draw(renderer, bounds);
        } else {
            let tone = |color| {
                let color = if self.dim { faded(color) } else { color };
                fade(color, self.opacity)
            };
            disc(renderer, x, y, half, tone(self.color));
            let size = (self.size * 0.4).round();
            let letter = self.letter.clone();
            centered(renderer, letter, SEMI, size, tone(WHITE), bounds);
        }
        if let Some(online) = self.online {
            // A foto e a letra saem por cima de tudo na mesma camada: a bolinha vai em outra.
            let at = bounds.x + bounds.width - 5.0;
            let down = bounds.y + bounds.height - 5.0;
            renderer.with_layer(bounds.expand(4.0), |renderer| {
                disc(renderer, at, down, 7.0, self.ground);
                disc(renderer, at, down, 5.0, if online { LEAF } else { FAINT });
            });
        }
    }
}

impl<'a, Message: 'a> From<Avatar> for Element<'a, Message> {
    fn from(avatar: Avatar) -> Self {
        Element::new(avatar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_inicial_e_maiuscula_e_emoji_fica_inteiro() {
        assert_eq!(initial("  ágata"), "Á");
        assert_eq!(initial("👩‍🚀 Bia"), "👩‍🚀");
        assert_eq!(initial("🇧🇷"), "🇧🇷");
        assert_eq!(initial("   "), "?");
    }

    #[test]
    fn a_cor_de_cada_um_e_a_mesma_da_versao_com_navegador() {
        // Conferido com a conta do `Avatar.svelte`: "ana" dá 96724, e o resto por 6 é 4.
        assert_eq!(color_of("ana"), FACES[4]);
        assert_eq!(color_of(""), FACES[0]);
        // Um id longo dá a volta no número sem quebrar.
        let _ = color_of(&"z".repeat(500));
    }
}
