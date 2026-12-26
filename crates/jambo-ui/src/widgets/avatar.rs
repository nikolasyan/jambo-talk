//! A foto de alguém ou a inicial, com o anel verde de quem fala e a bolinha de online.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use iced::{
    advanced::{
        layout, mouse, renderer,
        widget::{tree, Tree, Widget},
        Clipboard, Layout, Renderer as _, Shell,
    },
    window, Color, Element, Event, Length, Rectangle, Size, Theme,
};
use unicode_segmentation::UnicodeSegmentation;

use super::{disc, line::centered};
use crate::{
    gpu::sprites::{Photo, Source, Sprite},
    theme::{fade, FACES, FAINT, LEAF, SEMI, SIDE, WHITE},
};

/// Uma foto que se mexe: os quadros, e quanto dura cada um.
#[derive(Debug, Clone, PartialEq)]
pub struct Moving {
    frames: Arc<[(Duration, Photo)]>,
    total: Duration,
}

impl Moving {
    /// `None` se não há o que mexer.
    pub fn new(frames: Vec<(Duration, Photo)>) -> Option<Self> {
        let still = frames.len() < 2 || frames.iter().any(|(time, _)| time.is_zero());
        let total = frames.iter().map(|(time, _)| *time).sum();
        (!still).then(|| Self {
            frames: frames.into(),
            total,
        })
    }

    /// O quadro depois de tanto tempo rodando, e quanto falta pro próximo.
    fn at(&self, since: Duration) -> (&Photo, Duration) {
        let mut left = since.as_nanos() % self.total.as_nanos();
        for (time, photo) in &*self.frames {
            let time = time.as_nanos();
            if left < time {
                return (photo, Duration::from_nanos((time - left) as u64));
            }
            left -= time;
        }
        // O resto da conta é sempre menor que a soma.
        (&self.frames[0].1, self.frames[0].0)
    }
}

/// Quando a foto começou a se mexer, e a hora do quadro de agora.
type Playing = Option<(Instant, Instant)>;

pub struct Avatar {
    letter: String,
    color: Color,
    photo: Option<Photo>,
    moving: Option<Moving>,
    playing: bool,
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
        moving: None,
        playing: false,
        size,
        speaking: false,
        online: None,
        ground: SIDE,
        dim: false,
        opacity: 1.0,
    }
}

impl Avatar {
    /// Põe o anel e mexe a foto.
    pub fn speaking(mut self, speaking: bool) -> Self {
        self.speaking = speaking;
        self.playing(speaking)
    }

    /// Só mexe a foto, sem o anel. Parada, ela mostra a `photo`.
    pub fn playing(mut self, playing: bool) -> Self {
        self.playing = playing;
        self
    }

    /// Os quadros, se a foto se mexe.
    pub fn moving(mut self, moving: Option<Moving>) -> Self {
        self.moving = moving;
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
pub fn color_of(id: &str) -> Color {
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
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Playing>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Playing::None)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state: &mut Playing = tree.state.downcast_mut();
        let moving = self.moving.as_ref().filter(|_| self.playing);
        let Some(moving) = moving.filter(|_| layout.bounds().intersects(viewport)) else {
            *state = None; // Na próxima fala, começa do primeiro quadro.
            return;
        };
        let since = state.map_or(*now, |(since, _)| since);
        *state = Some((since, *now));
        let (_, next) = moving.at(now.saturating_duration_since(since));
        shell.request_redraw_at(*now + next);
    }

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
        tree: &Tree,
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
        let playing: &Playing = tree.state.downcast_ref();
        let frame = playing.as_ref().and_then(|(since, now)| {
            let moving = self.moving.as_ref().filter(|_| self.playing)?;
            Some(moving.at(now.saturating_duration_since(*since)).0)
        });
        if let Some(photo) = frame.or(self.photo.as_ref()) {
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
    fn a_foto_que_se_mexe_da_a_volta_e_diz_quando_troca() {
        let photo = || Photo::new(1, 1, vec![0; 4]).unwrap();
        let ms = Duration::from_millis;
        let (a, b) = (photo(), photo());
        let moving = Moving::new(vec![(ms(100), a.clone()), (ms(50), b.clone())]).unwrap();
        assert_eq!(moving.at(ms(0)), (&a, ms(100)));
        assert_eq!(moving.at(ms(99)), (&a, ms(1)));
        assert_eq!(moving.at(ms(100)), (&b, ms(50)));
        assert_eq!(moving.at(ms(150)), (&a, ms(100)));
        assert_eq!(moving.at(ms(150 * 9_000_000 + 120)), (&b, ms(30)));
        assert!(Moving::new(vec![(ms(100), photo())]).is_none(), "um só");
        assert!(Moving::new(vec![(ms(0), photo()), (ms(0), photo())]).is_none());
    }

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
