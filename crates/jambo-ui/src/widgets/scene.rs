//! Ícones e desenhos soltos na tela, parados ou se mexendo.

use std::time::Instant;

use iced::{
    advanced::{
        layout, mouse, renderer,
        widget::{tree, Tree, Widget},
        Clipboard, Layout, Renderer as _, Shell,
    },
    window, Color, Element, Event, Length, Rectangle, Size, Theme,
};

use crate::{
    art::{self, Icon, Picture},
    gpu::sprites::{Photo, Source, Sprite},
};

/// Um desenho parado, de tamanho fixo.
pub struct Still {
    sprite: Sprite,
    size: Size,
    /// Pinta com a cor do texto em volta.
    inherit: bool,
}

/// Um ícone. Sem cor, fica da cor do texto em volta.
pub fn icon(icon: Icon, size: f32, color: impl Into<Option<Color>>) -> Still {
    let color = color.into();
    let mut sprite = Sprite::picture(Picture::Icon(icon));
    sprite.tint = color;
    Still {
        sprite,
        size: Size::new(size, size),
        inherit: color.is_none(),
    }
}

/// Um desenho com as cores dele, com esta largura.
pub fn sprite(picture: Picture, width: f32) -> Still {
    Still {
        sprite: Sprite::picture(picture),
        size: Size::new(width, art::height_for(picture, width)),
        inherit: false,
    }
}

/// Uma imagem que veio de fora, cobrindo este espaço.
pub fn photo(photo: Photo, size: Size) -> Still {
    Still {
        sprite: Sprite::new(Source::Photo(photo)),
        size,
        inherit: false,
    }
}

impl Still {
    pub fn tint(mut self, color: Color) -> Self {
        self.sprite.tint = Some(color);
        self
    }

    /// Arredonda os cantos de cima e os de baixo.
    pub fn corners(mut self, top: f32, bottom: f32) -> Self {
        self.sprite.corners = (top, bottom);
        self
    }

    pub fn round(mut self) -> Self {
        self.sprite.round = true;
        self
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Still {
    fn size(&self) -> Size<Length> {
        Size::new(self.size.width.into(), self.size.height.into())
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.size.width, self.size.height)
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut iced::Renderer,
        _: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if layout.bounds().intersects(viewport) {
            let mut sprite = self.sprite.clone();
            if self.inherit {
                sprite.tint = Some(style.text_color);
            }
            sprite.draw(renderer, layout.bounds());
        }
    }
}

impl<'a, Message: 'a> From<Still> for Element<'a, Message> {
    fn from(still: Still) -> Self {
        Element::new(still)
    }
}

type Draw<'a> = Box<dyn Fn(Rectangle, Instant) -> Vec<(Sprite, Rectangle)> + 'a>;

/// Desenhos que se mexem, em qualquer lugar do espaço dado. Só pede pra redesenhar
/// enquanto há algo se mexendo, e avisa quando chega a hora marcada.
pub struct Scene<'a, Message> {
    draw: Draw<'a>,
    moving: bool,
    alarm: Option<(Instant, Message)>,
}

impl<'a, Message> Scene<'a, Message> {
    /// `draw` recebe o espaço e a hora e devolve os desenhos, do fundo pra frente.
    pub fn new(
        draw: impl Fn(Rectangle, Instant) -> Vec<(Sprite, Rectangle)> + 'a,
        moving: bool,
    ) -> Self {
        Self {
            draw: Box::new(draw),
            moving,
            alarm: None,
        }
    }

    pub fn alarm(mut self, alarm: Option<(Instant, Message)>) -> Self {
        self.alarm = alarm;
        self
    }
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for Scene<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Option<Instant>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(None::<Instant>)
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            *tree.state.downcast_mut() = Some(*now);
            match &self.alarm {
                Some((at, message)) if at <= now => shell.publish(message.clone()),
                Some((at, _)) => shell.request_redraw_at(*at),
                None => {}
            }
            if self.moving {
                shell.request_redraw();
            }
        }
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
        let now: &Option<Instant> = tree.state.downcast_ref();
        let sprites = (self.draw)(layout.bounds(), now.unwrap_or_else(Instant::now));
        let clip = layout.bounds().intersection(viewport);
        if let Some(clip) = clip.filter(|_| !sprites.is_empty()) {
            renderer.with_layer(clip, |renderer| {
                for (sprite, bounds) in sprites {
                    sprite.draw(renderer, bounds);
                }
            });
        }
    }
}

impl<'a, Message: Clone + 'a> From<Scene<'a, Message>> for Element<'a, Message> {
    fn from(scene: Scene<'a, Message>) -> Self {
        Element::new(scene)
    }
}
