//! As peças que o iced não tem, ou não tem do jeito da v0.1.3.

pub mod anchor;
pub mod avatar;
pub mod basket;
pub mod catch;
pub mod focus;
pub mod footed;
pub mod line;
pub mod loader;
pub mod meter;
pub mod press;
pub mod range;
pub mod scene;
pub mod shade;
pub mod spot;
pub mod wiggle;

pub use anchor::Anchor;
pub use avatar::{avatar, Avatar, Moving};
pub use line::Line;
pub use press::{Face, Press};
pub use range::Range;
pub use scene::icon;

use iced::{
    advanced::{renderer, Renderer as _},
    Border, Color, Rectangle, Shadow,
};

/// Um retângulo cheio, com ou sem borda.
fn quad(
    renderer: &mut iced::Renderer,
    bounds: Rectangle,
    border: Border,
    shadow: Shadow,
    color: Color,
) {
    if bounds.width > 0.0 && bounds.height > 0.0 {
        let quad = renderer::Quad {
            bounds,
            border,
            shadow,
            ..renderer::Quad::default()
        };
        renderer.fill_quad(quad, color);
    }
}

/// Um círculo cheio com o centro em `x`, `y`.
fn disc(renderer: &mut iced::Renderer, x: f32, y: f32, radius: f32, color: Color) {
    let bounds = Rectangle {
        x: x - radius,
        y: y - radius,
        width: radius * 2.0,
        height: radius * 2.0,
    };
    quad(
        renderer,
        bounds,
        crate::theme::border(crate::theme::CLEAR, 0.0, radius),
        Shadow::default(),
        color,
    );
}

/// O contorno de quem está com o foco do teclado: 2 de grossura, afastado 2.
fn ring(renderer: &mut iced::Renderer, bounds: Rectangle, radius: iced::border::Radius) {
    let grow = |r: f32| if r > 0.0 { r + 4.0 } else { 0.0 };
    let radius = iced::border::Radius {
        top_left: grow(radius.top_left),
        top_right: grow(radius.top_right),
        bottom_right: grow(radius.bottom_right),
        bottom_left: grow(radius.bottom_left),
    };
    quad(
        renderer,
        bounds.expand(4.0),
        crate::theme::border(crate::theme::PINK, 2.0, radius),
        Shadow::default(),
        crate::theme::CLEAR,
    );
}
