//! O que se repete nas telas: botões, campos, etiquetas e a casca das janelinhas.

use std::time::Duration;

use iced::{
    border::Radius,
    widget::{
        column, container, row, scrollable, space, text::LineHeight, text_input, tooltip, TextInput,
    },
    Alignment, Color, Element, Length, Padding,
};

use crate::{
    art::Icon,
    gpu::noise::noise,
    theme::{self, border, *},
    ui::{Local, Message, Ui},
    widgets::{icon, line::spaced, shade::Shade, Face, Line, Press},
};

pub type El<'a> = Element<'a, Message>;

/// O que pode não estar ali. Ocupa sempre o mesmo lugar na lista, pra o resto não perder o
/// foco nem a posição quando ele aparece.
pub fn opt<'a, E: Into<El<'a>>>(content: Option<E>) -> El<'a> {
    content.map_or_else(|| space().into(), Into::into)
}

/// Uma opção de menu: faz isto e fecha ele.
pub fn chosen(message: impl Into<Message>) -> Message {
    Local::Chosen(Box::new(message.into())).into()
}

pub fn sides(vertical: f32, horizontal: f32) -> Padding {
    Padding::from([vertical, horizontal])
}

fn button<'a>(
    content: impl Into<El<'a>>,
    face: Face,
    height: f32,
    side: f32,
) -> Press<'a, Message> {
    Press::new(content, face)
        .height(height)
        .padding(sides(0.0, side))
}

/// O botão principal: rosa cheio.
pub fn primary<'a>(label: &str, height: f32, side: f32, size: f32) -> Press<'a, Message> {
    let face = Face::new(JAMBO, PILL).text(WHITE);
    button(Line::new(label, size).font(BOLD), face, height, side)
}

/// O botão secundário: só o contorno.
pub fn ghost<'a>(label: &str, height: f32, side: f32, size: f32) -> Press<'a, Message> {
    let face = Face::bare(PILL).line(LINE).text(INK).off(0.5);
    button(Line::new(label, size).font(BOLD), face, height, side)
}

pub fn with_icon<'a>(shape: Icon, size: f32, gap: f32, label: Line) -> El<'a> {
    row![icon(shape, size, None), label]
        .spacing(gap)
        .align_y(Alignment::Center)
        .into()
}

pub fn ghost_icon<'a>(shape: Icon, label: &str) -> Press<'a, Message> {
    let face = Face::bare(PILL).line(LINE).text(INK).off(0.5);
    let label = Line::new(label, 14.0).font(BOLD);
    button(with_icon(shape, 18.0, 8.0, label), face, 40.0, 16.0)
}

/// O botãozinho quadrado das caixas de Ajustes.
pub fn small<'a>(label: &str) -> Press<'a, Message> {
    let face = Face::new(SIDE, 8.0).line(LINE).text(INK).off(0.5);
    button(Line::new(label, 12.0).font(BOLD), face, 32.0, 12.0)
}

/// Só o ícone, com o fundo aparecendo com o mouse em cima.
pub fn icon_button<'a>(shape: Icon, size: f32, side: f32, color: Color) -> Press<'a, Message> {
    let face = Face::bare(8.0).text(color).hover(RAISED).hover_text(INK);
    Press::new(icon(shape, size, None), face)
        .width(side)
        .height(side)
}

pub fn link<'a>(label: &str, size: f32) -> Press<'a, Message> {
    let line = Line::new(label, size).underline();
    Press::new(line, Face::bare(2.0).text(PINK_SOFT))
}

/// A explicação que aparece com o mouse parado em cima.
pub fn tip<'a>(content: impl Into<El<'a>>, text: impl Into<String>) -> El<'a> {
    let text = theme::body(text.into(), 12.0).color(INK_SOFT);
    let bubble = container(text)
        .max_width(300)
        .padding(sides(5.0, 10.0))
        .style(floating(SIDE_DEEP, LINE, 8.0));
    tooltip(content, bubble, tooltip::Position::Top)
        .gap(6)
        .delay(Duration::from_millis(500))
        .into()
}

/// Um campo de texto de 44 de altura.
pub fn field<'a>(
    hint: &str,
    value: &str,
    on_input: impl Fn(String) -> Message + 'a,
) -> TextInput<'a, Message> {
    text_input(hint, value)
        .on_input(on_input)
        .on_submit(Local::Submit.into())
        .font(BODY)
        .size(15)
        .line_height(LineHeight::Absolute(22.0.into()))
        .padding(sides(11.0, 14.0))
        .style(theme::field_style)
}

pub fn labeled<'a>(label: &str, content: impl Into<El<'a>>) -> El<'a> {
    column![
        Line::new(label, 13.0).font(SEMI).color(INK_SOFT),
        content.into()
    ]
    .spacing(8)
    .into()
}

pub fn error_text<'a>(text: impl Into<String>, size: f32) -> El<'a> {
    theme::body(text.into(), size).color(PINK_SOFT).into()
}

pub fn help<'a>(text: impl Into<String>) -> El<'a> {
    theme::body(text.into(), 12.0).color(MUTED).into()
}

/// "AO VIVO", em vermelho.
pub fn live<'a>(size: f32, side: f32, radius: f32) -> El<'a> {
    container(spaced("AO VIVO", size, BOLD, size * 0.06))
        .padding(sides(size * 0.12, side))
        .style(move |theme| container::Style {
            text_color: Some(WHITE),
            ..surface(JAMBO, None, radius)(theme)
        })
        .into()
}

/// Rótulo de uma lista, com as letras afastadas.
pub fn caption<'a>(text: &str) -> El<'a> {
    container(spaced(text, 11.0, BOLD, 11.0 * 0.08))
        .style(|_| container::Style {
            text_color: Some(FAINT),
            ..container::Style::default()
        })
        .into()
}

pub fn dot<'a>(size: f32, color: Color) -> El<'a> {
    container(space().width(size).height(size))
        .style(surface(color, None, PILL))
        .into()
}

/// Uma linha fina.
pub fn rule<'a>(color: Color) -> El<'a> {
    container(space().width(Length::Fill).height(1))
        .style(surface(color, None, 0.0))
        .into()
}

pub fn scroll<'a>(content: impl Into<El<'a>>) -> scrollable::Scrollable<'a, Message> {
    let bar = scrollable::Scrollbar::new()
        .width(10)
        .scroller_width(6)
        .margin(2);
    scrollable(content)
        .direction(scrollable::Direction::Vertical(bar))
        .style(theme::scroll_style)
}

/// No meio da altura `min`, ou do topo se não couber.
pub fn middle<'a>(min: f32, content: impl Into<El<'a>>) -> El<'a> {
    // Com largura zero, a `row` jogaria fora quem segura a altura.
    let pole = space().width(0.01).height(min);
    row![pole, content.into()].align_y(Alignment::Center).into()
}

/// O fundo que se mexe, se estiver ligado em Ajustes.
pub fn ground<'a>(ui: &Ui, app: &jambo_app::App) -> El<'a> {
    let on = app.prefs().animated_background;
    let noise = on.then(|| Element::new(noise(ui.still())));
    // Parado ou não, ocupa tudo: é a primeira camada, e dá o tamanho às outras.
    container(opt(noise))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Uma caixa de Ajustes.
pub fn boxed<'a>(content: impl Into<El<'a>>) -> container::Container<'a, Message> {
    container(content)
        .width(Length::Fill)
        .padding(12)
        .style(surface(RAISED, None, 10.0))
}

/// A janelinha: título, X e o conteúdo, com o fundo escuro em volta.
pub struct Panel<'a> {
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub width: f32,
    /// Sem ela, a do conteúdo.
    pub height: Option<f32>,
    /// Formulário pequeno: sem a linha que separa o título.
    pub compact: bool,
    pub on_close: Message,
}

impl<'a> Panel<'a> {
    pub fn show(self, content: impl Into<El<'a>>) -> El<'a> {
        let title = theme::title(self.title, 20.0).width(Length::Fill);
        let subtitle = self.subtitle.map(|s| theme::body(s, 13.0).color(MUTED));
        let words = match subtitle {
            Some(subtitle) => column![title, subtitle].spacing(6),
            None => column![title],
        };
        let close = icon_button(Icon::X, 20.0, 32.0, MUTED).on_press(self.on_close.clone());
        let align = if self.subtitle.is_some() {
            Alignment::Start
        } else {
            Alignment::Center
        };
        let header = row![words.width(Length::Fill), close]
            .spacing(12)
            .align_y(align);
        let padding = if self.compact {
            Padding::from([24.0, 24.0]).bottom(0)
        } else {
            Padding::from([20.0, 24.0]).bottom(16)
        };
        let line = opt((!self.compact).then(|| rule(LINE_SOFT)));
        let panel = column![container(header).padding(padding), line, content.into()];
        let mut panel = container(panel)
            .max_width(self.width)
            .width(Length::Fill)
            .padding(1)
            .style(surface(SIDE, Some(LINE), 14.0));
        if let Some(height) = self.height {
            panel = panel.max_height(height).height(Length::Fill);
        }
        Shade::new(panel, self.on_close).into()
    }
}

pub fn corners(left: f32, right: f32) -> Radius {
    Radius {
        top_left: left,
        top_right: right,
        bottom_right: right,
        bottom_left: left,
    }
}

/// Fundo de uma coluna, com uma linha de um lado só. Na `row`, a linha é um filho.
pub fn vertical_rule<'a>(color: Color) -> El<'a> {
    container(space().width(1).height(Length::Fill))
        .style(move |_| container::Style {
            background: Some(color.into()),
            border: border(CLEAR, 0.0, 0.0),
            ..container::Style::default()
        })
        .into()
}
