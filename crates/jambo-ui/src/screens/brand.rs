//! A fruta do Jambo com o nome e "TALK" embaixo ou do lado.

use iced::{
    widget::{column, row},
    Alignment,
};

use super::parts::{tip, El};
use crate::{
    art::Picture,
    theme::*,
    ui::Message,
    widgets::{line::spaced, scene::sprite, wiggle::Wiggle, Face, Line, Press},
};

fn name(size: f32) -> Line {
    let size = (size * 0.66).round();
    Line::new("Jambo", size).font(BRAND).line_height(1.0)
}

fn talk<'a>() -> El<'a> {
    let letters = spaced("TALK", 10.0, BOLD, 1.6);
    iced::widget::container(letters)
        .style(|_| iced::widget::container::Style {
            text_color: Some(FAINT),
            ..Default::default()
        })
        .into()
}

pub fn stacked<'a>(size: f32) -> El<'a> {
    row![
        sprite(Picture::Jambo, size),
        column![name(size), talk()].spacing(4)
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

pub fn plain<'a>(size: f32) -> El<'a> {
    with_fruit(sprite(Picture::Jambo, size).into(), size, 8.0)
}

fn with_fruit(fruit: El<'_>, size: f32, gap: f32) -> El<'_> {
    // "TALK" fica na mesma linha de base do nome.
    let drop = ((size * 0.66).round() - 10.0) * 0.32;
    let talk = iced::widget::container(talk()).padding(iced::Padding::ZERO.top(drop));
    row![
        fruit,
        row![name(size), talk].spacing(6).align_y(Alignment::Center)
    ]
    .spacing(gap)
    .align_y(Alignment::Center)
    .into()
}

/// Quanto o botão da fruta passa dela, em volta.
pub const ROOM: f32 = 6.0;

/// A fruta vira um botão. Parece só o logo; balança ao passar o mouse, pra dar a dica.
pub fn with_button<'a>(size: f32, on_fruit: Message, still: bool) -> El<'a> {
    let fruit = Press::new(Wiggle::new(size, still), Face::bare(PILL))
        .padding(ROOM)
        .on_press(on_fruit);
    with_fruit(tip(fruit, "Cesta de jambos"), size, 8.0 - ROOM)
}
