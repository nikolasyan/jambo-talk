//! Cores, letras, medidas e estilos, num lugar só. São os valores da v0.1.3 (`src/app.css`).

use iced::{
    border::Radius,
    font::{Family, Weight},
    widget::{container, scrollable, text, text::LineHeight, text_input},
    Background, Border, Color, Font, Pixels, Shadow, Size, Theme, Vector,
};

pub const fn hex(rgb: u32) -> Color {
    Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub const BG: Color = hex(0x060305);
pub const SIDE: Color = hex(0x1a1216);
pub const SIDE_DEEP: Color = hex(0x140d10);
pub const LINE: Color = hex(0x3a2830);
pub const LINE_SOFT: Color = hex(0x2a1720);
pub const TILE: Color = hex(0x1e1116);
pub const RAISED: Color = hex(0x2a1720);
pub const SELECTED: Color = hex(0x2e1f26);

pub const INK: Color = hex(0xfff2ef);
pub const INK_SOFT: Color = hex(0xf2e2de);
pub const MUTED: Color = hex(0xcdb8be);
pub const FAINT: Color = hex(0xb39aa2);

pub const JAMBO: Color = hex(0xe0244f);
pub const JAMBO_DEEP: Color = hex(0xa3122e);
pub const PINK: Color = hex(0xff5c7c);
pub const PINK_SOFT: Color = hex(0xff9ba8);
/// O erro na faixa de atualização: o `PINK_SOFT` some no fundo dela.
pub const BANNER_ERROR: Color = hex(0xffd0d6);
pub const LEAF: Color = hex(0x4fd98e);
/// Fundo do que está ligado, atrás do verde.
pub const LEAF_BG: Color = hex(0x123524);
pub const AMBER: Color = hex(0xe8a94a);
pub const MUTE_BG: Color = hex(0x4a0e1e);
/// Fundo e borda dos avisos de erro.
pub const ALERT_BG: Color = hex(0x2a0f17);
pub const ALERT_LINE: Color = hex(0x7a2338);
/// Borda dos campos de texto.
pub const FIELD_LINE: Color = hex(0x3b2630);
/// Atrás das janelinhas.
pub const SHADE: Color = Color { a: 0.7, ..BG };
pub const WHITE: Color = Color::WHITE;
pub const CLEAR: Color = Color::TRANSPARENT;

/// Fundos de quem não tem foto, pelo id da pessoa.
pub const FACES: [Color; 6] = [
    hex(0x2e5e8c),
    hex(0x7a3e78),
    hex(0x8a5a1f),
    hex(0x2f6e5b),
    hex(0x5a4a8a),
    hex(0x3b4552),
];

/// Janela do programa: como abre e o mínimo.
pub const WINDOW: Size = Size::new(1200.0, 720.0);
pub const WINDOW_MIN: Size = Size::new(960.0, 560.0);

pub const SIDEBAR: f32 = 272.0;
pub const MEMBERS: f32 = 240.0;
/// A coluna da direita recolhida.
pub const RAIL: f32 = 48.0;
pub const HEADER: f32 = 64.0;

const fn font(name: &'static str, weight: Weight) -> Font {
    Font {
        family: Family::Name(name),
        weight,
        ..Font::DEFAULT
    }
}

pub const BODY: Font = font("Nunito Sans", Weight::Normal);
// O arquivo deste peso se apresenta com outro nome de família. O mesmo vale pro `BRAND`.
pub const SEMI: Font = font("Nunito Sans SemiBold", Weight::Semibold);
pub const BOLD: Font = font("Nunito Sans", Weight::Bold);
pub const TITLE: Font = font("Outfit", Weight::Bold);
pub const BRAND: Font = font("Outfit ExtraBold", Weight::ExtraBold);
/// Do código do grupo. Vem do Windows.
pub const CODE: Font = font("Consolas", Weight::Normal);

/// As letras que vão dentro do programa: passe todas pro `iced` ao abrir.
pub fn fonts() -> [&'static [u8]; 5] {
    [
        include_bytes!("../fonts/nunito-sans-400.ttf"),
        include_bytes!("../fonts/nunito-sans-600.ttf"),
        include_bytes!("../fonts/nunito-sans-700.ttf"),
        include_bytes!("../fonts/outfit-700.ttf"),
        include_bytes!("../fonts/outfit-800.ttf"),
    ]
}

pub const TEXT_SIZE: Pixels = Pixels(14.0);
pub const LINE_HEIGHT: LineHeight = LineHeight::Relative(1.45);
const TITLE_HEIGHT: LineHeight = LineHeight::Relative(1.2);

pub type Text<'a> = text::Text<'a>;

pub fn body<'a>(content: impl text::IntoFragment<'a>, size: f32) -> Text<'a> {
    text(content)
        .font(BODY)
        .size(size)
        .line_height(LINE_HEIGHT)
        .wrapping(text::Wrapping::WordOrGlyph)
}

pub fn semi<'a>(content: impl text::IntoFragment<'a>, size: f32) -> Text<'a> {
    body(content, size).font(SEMI)
}

pub fn bold<'a>(content: impl text::IntoFragment<'a>, size: f32) -> Text<'a> {
    body(content, size).font(BOLD)
}

pub fn title<'a>(content: impl text::IntoFragment<'a>, size: f32) -> Text<'a> {
    text(content)
        .font(TITLE)
        .size(size)
        .line_height(TITLE_HEIGHT)
        .wrapping(text::Wrapping::WordOrGlyph)
}

/// O tema do `iced`, pro que não tem estilo próprio.
pub fn theme() -> Theme {
    Theme::custom(
        "Jambo",
        iced::theme::Palette {
            background: BG,
            text: INK,
            primary: JAMBO,
            success: LEAF,
            warning: AMBER,
            danger: PINK,
        },
    )
}

pub fn fade(color: Color, by: f32) -> Color {
    Color {
        a: color.a * by,
        ..color
    }
}

pub fn border(color: Color, width: f32, radius: impl Into<Radius>) -> Border {
    Border {
        color,
        width,
        radius: radius.into(),
    }
}

/// Redondo dos dois lados, qualquer que seja a altura.
pub const PILL: f32 = 99.0;

/// A sombra do que flutua: menus e avisos.
pub const FLOAT: Shadow = Shadow {
    color: Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.5,
    },
    offset: Vector::new(0.0, 12.0),
    blur_radius: 32.0,
};

/// Um fundo de uma cor só, com ou sem borda.
pub fn surface(
    background: Color,
    line: Option<Color>,
    radius: impl Into<Radius>,
) -> impl Fn(&Theme) -> container::Style {
    let radius = radius.into();
    move |_| container::Style {
        background: Some(Background::Color(background)),
        border: border(line.unwrap_or(CLEAR), f32::from(line.is_some()), radius),
        ..container::Style::default()
    }
}

pub fn floating(
    background: Color,
    line: Color,
    radius: f32,
) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(background)),
        border: border(line, 1.0, radius),
        shadow: FLOAT,
        ..container::Style::default()
    }
}

/// Campo de texto. Com o foco, a borda fica rosa, como o contorno da v0.1.3.
pub fn field_style(_: &Theme, status: text_input::Status) -> text_input::Style {
    let focused = matches!(status, text_input::Status::Focused { .. });
    text_input::Style {
        background: Background::Color(BG),
        border: if focused {
            border(PINK, 2.0, 8.0)
        } else {
            border(FIELD_LINE, 1.0, 8.0)
        },
        icon: MUTED,
        placeholder: FAINT,
        value: INK,
        selection: fade(JAMBO, 0.6),
    }
}

/// O código do grupo em Ajustes: parece só um texto, mas dá pra selecionar.
pub fn plain_field(_: &Theme, _: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Background::Color(CLEAR),
        border: Border::default(),
        icon: MUTED,
        placeholder: FAINT,
        value: INK,
        selection: fade(JAMBO, 0.6),
    }
}

pub fn scroll_style(_: &Theme, status: scrollable::Status) -> scrollable::Style {
    let active = !matches!(status, scrollable::Status::Active { .. });
    let rail = scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: Background::Color(if active { hex(0x6b5159) } else { hex(0x4a363e) }),
            border: border(CLEAR, 0.0, PILL),
        },
    };
    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
        auto_scroll: scrollable::AutoScroll {
            background: Background::Color(SIDE),
            border: border(LINE, 1.0, PILL),
            shadow: Shadow::default(),
            icon: INK,
        },
    }
}
