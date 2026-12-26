//! Os desenhos: ícones, a fruta, a cesta e a Terra. Cada um é descrito com os caminhos dos
//! SVG da v0.1.3 e vira imagem aqui, no tamanho exato da tela. Quem mostra é `sprites.rs`.

use tiny_skia::{
    FillRule, GradientStop, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Point,
    RadialGradient, Shader, SpreadMode, Stroke, StrokeDash, Transform,
};

/// Ícones de traço, numa grade de 24.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Icon {
    Mic,
    MicOff,
    Headphones,
    HeadphonesOff,
    Volume,
    VolumeOff,
    Logout,
    Camera,
    CameraOff,
    ImagePlus,
    Monitor,
    MonitorOff,
    Window,
    Maximize,
    Minimize,
    Grid,
    Eye,
    EyeOff,
    ChevronLeft,
    ChevronUp,
    ChevronDown,
    ChevronsRight,
    Signal,
    Check,
    X,
    Alert,
    Refresh,
    Settings,
    Download,
    Plus,
    Users,
    Pencil,
}

const SLASH: &str = "M2 2l20 20";

impl Icon {
    pub const ALL: [Icon; 32] = [
        Self::Mic,
        Self::MicOff,
        Self::Headphones,
        Self::HeadphonesOff,
        Self::Volume,
        Self::VolumeOff,
        Self::Logout,
        Self::Camera,
        Self::CameraOff,
        Self::ImagePlus,
        Self::Monitor,
        Self::MonitorOff,
        Self::Window,
        Self::Maximize,
        Self::Minimize,
        Self::Grid,
        Self::Eye,
        Self::EyeOff,
        Self::ChevronLeft,
        Self::ChevronUp,
        Self::ChevronDown,
        Self::ChevronsRight,
        Self::Signal,
        Self::Check,
        Self::X,
        Self::Alert,
        Self::Refresh,
        Self::Settings,
        Self::Download,
        Self::Plus,
        Self::Users,
        Self::Pencil,
    ];

    /// O caminho, e se leva o risco de "desligado" por cima.
    fn path(self) -> (&'static str, bool) {
        match self {
            Self::MicOff => (Self::Mic.path().0, true),
            Self::HeadphonesOff => (Self::Headphones.path().0, true),
            Self::CameraOff => (Self::Camera.path().0, true),
            Self::MonitorOff => (Self::Monitor.path().0, true),
            _ => (self.plain(), false),
        }
    }

    fn plain(self) -> &'static str {
        match self {
            Self::Mic | Self::MicOff => "M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z M19 10v2a7 7 0 0 1-14 0v-2 M12 19v3",
            Self::Headphones | Self::HeadphonesOff => "M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3",
            Self::Volume => "M11 5 6 9H2v6h4l5 4V5Z M15.5 8.5a5 5 0 0 1 0 7",
            Self::VolumeOff => "M11 5 6 9H2v6h4l5 4V5Z M22 9l-6 6 M16 9l6 6",
            Self::Logout => "M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4 M16 17l5-5-5-5 M21 12H9",
            Self::Camera | Self::CameraOff => "m16 13 5.2 3.1a.5.5 0 0 0 .8-.4V8.3a.5.5 0 0 0-.8-.4L16 11 M4 6h10a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2Z",
            Self::ImagePlus => "M16 5h6 M19 2v6 M21 11.5V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h7.5 M21 15l-3.1-3.1a2 2 0 0 0-2.8 0L6 21 M7 9a2 2 0 1 0 4 0a2 2 0 1 0-4 0",
            Self::Monitor | Self::MonitorOff => "M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z M8 21h8 M12 17v4",
            Self::Window => "M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Z M2 9h20",
            Self::Maximize => "M15 3h6v6 M9 21H3v-6 M21 3l-7 7 M3 21l7-7",
            Self::Minimize => "M4 14h6v6 M20 10h-6V4 M14 10l7-7 M3 21l7-7",
            Self::Grid => "M4 3h6v7H4Z M14 3h6v7h-6Z M4 14h6v7H4Z M14 14h6v7h-6Z",
            Self::Eye => "M2 12a12 12 0 0 1 20 0 12 12 0 0 1-20 0Z M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z",
            Self::EyeOff => "M10.7 5.1A10 10 0 0 1 22 12a13 13 0 0 1-1.7 2.7 M6.6 6.6A13 13 0 0 0 2 12a10 10 0 0 0 15.4 5.4 M9.9 9.9a3 3 0 1 0 4.2 4.2 M2 2l20 20",
            Self::ChevronLeft => "m15 18-6-6 6-6",
            Self::ChevronUp => "m18 15-6-6-6 6",
            Self::ChevronDown => "m6 9 6 6 6-6",
            Self::ChevronsRight => "m6 17 5-5-5-5 M13 17l5-5-5-5",
            Self::Signal => "M4 20v-4 M9.5 20v-8 M15 20V8 M20.5 20V4",
            Self::Check => "M20 6 9 17l-5-5",
            Self::X => "M18 6 6 18 M6 6l12 12",
            Self::Alert => "M12 9v4 M12 17h.01 M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z",
            Self::Refresh => "M21 12a9 9 0 0 1-15.5 6.2L3 16 M3 12a9 9 0 0 1 15.5-6.2L21 8 M21 3v5h-5 M3 21v-5h5",
            Self::Settings => "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1Z",
            Self::Download => "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4 M7 10l5 5 5-5 M12 15V3",
            Self::Plus => "M12 5v14 M5 12h14",
            Self::Users => "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2 M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8Z M22 21v-2a4 4 0 0 0-3-3.9 M16 3.1a4 4 0 0 1 0 7.8",
            Self::Pencil => "M17 3a2.8 2.8 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z M15 5l4 4",
        }
    }
}

/// Tudo o que sai como imagem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Picture {
    /// Em branco, pra ganhar a cor na hora de mostrar.
    Icon(Icon),
    Jambo,
    Splat,
    Wicker,
    /// A rodinha do carregamento, em branco: a grossura do traço em centésimos do tamanho.
    Spin(u8),
    /// A Terra sem os continentes.
    Globe,
    /// Uma volta inteira de continentes: o dobro da largura da Terra.
    Land,
    /// Luz e sombra por cima da Terra.
    Shade,
    /// O brilho em volta da Terra, uma vez e meia o tamanho dela.
    Halo,
    /// A órbita, tracejada.
    Ring,
    /// Um pedaço da Terra explodida.
    Shard(u8),
    Meteor,
    Trail,
    Flash,
    /// Uma argola fina, em branco.
    Wave,
    /// Um retângulo cheio, em branco.
    Block,
    /// O círculo tracejado que espera a foto, em branco.
    Dashes,
}

fn rgb(code: u32) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8((code >> 16) as u8, (code >> 8) as u8, code as u8, 255)
}

fn alpha(code: u32, a: f32) -> tiny_skia::Color {
    let mut color = rgb(code);
    color.apply_opacity(a);
    color
}

fn paint(color: tiny_skia::Color) -> Paint<'static> {
    Paint {
        shader: Shader::SolidColor(color),
        anti_alias: true,
        ..Paint::default()
    }
}

fn round(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

/// Um degradê redondo, com as posições dos tons de 0 a 1 do raio.
fn radial(at: (f32, f32), radius: f32, stops: &[(f32, tiny_skia::Color)]) -> Paint<'static> {
    let center = Point::from_xy(at.0, at.1);
    let stops = stops.iter().map(|(at, c)| GradientStop::new(*at, *c));
    let shader = RadialGradient::new(
        center,
        center,
        radius,
        stops.collect(),
        SpreadMode::Pad,
        Transform::identity(),
    );
    Paint {
        shader: shader.unwrap_or(Shader::SolidColor(tiny_skia::Color::TRANSPARENT)),
        anti_alias: true,
        ..Paint::default()
    }
}

fn circle(x: f32, y: f32, radius: f32) -> Option<Path> {
    PathBuilder::from_circle(x, y, radius)
}

/// Um pincel em cima de uma imagem, numa grade própria de `side` unidades.
struct Canvas {
    map: Pixmap,
    scale: Transform,
}

impl Canvas {
    fn fill(&mut self, path: Option<&Path>, paint: &Paint<'_>) {
        if let Some(path) = path {
            self.map
                .fill_path(path, paint, FillRule::Winding, self.scale, None);
        }
    }

    fn stroke(&mut self, path: Option<&Path>, paint: &Paint<'_>, stroke: &Stroke) {
        if let Some(path) = path {
            self.map.stroke_path(path, paint, stroke, self.scale, None);
        }
    }

    fn shape(&mut self, d: &str, color: u32) {
        self.fill(parse(d).as_ref(), &paint(rgb(color)));
    }

    fn line(&mut self, d: &str, color: u32, width: f32) {
        self.stroke(parse(d).as_ref(), &paint(rgb(color)), &round(width));
    }
}

/// O tamanho da imagem de um desenho mostrado com `width` pontos de largura.
pub fn height_for(picture: Picture, width: f32) -> f32 {
    match picture {
        Picture::Land => width / 2.0,
        Picture::Wicker => width * 56.0 / 120.0,
        _ => width,
    }
}

/// Desenha com `width` por `height` pontos da tela. `None` se o tamanho não serve.
pub fn draw(picture: Picture, width: u32, height: u32) -> Option<Pixmap> {
    let map = Pixmap::new(width, height)?;
    let grid = |units: f32| Transform::from_scale(width as f32 / units, width as f32 / units);
    let mut c = Canvas {
        map,
        scale: Transform::identity(),
    };
    let white = paint(tiny_skia::Color::WHITE);
    match picture {
        Picture::Icon(icon) => {
            c.scale = grid(24.0);
            let (path, off) = icon.path();
            let mut whole = PathBuilder::new();
            for d in [Some(path), off.then_some(SLASH)].into_iter().flatten() {
                whole.push_path(&parse(d)?);
            }
            c.stroke(whole.finish().as_ref(), &white, &round(2.0));
        }
        Picture::Jambo => {
            c.scale = grid(32.0);
            jambo(&mut c);
        }
        Picture::Splat => {
            c.scale = grid(100.0);
            splat(&mut c);
        }
        Picture::Wicker => {
            c.scale = grid(120.0);
            wicker(&mut c)?;
        }
        Picture::Spin(thick) => {
            c.scale = grid(100.0);
            let thick = f32::from(thick);
            let r = 50.0 - thick / 2.0;
            // Três quartos de volta: falta o quarto de cima.
            let d = 50.0 + r * std::f32::consts::FRAC_1_SQRT_2;
            let u = 100.0 - d;
            let path = format!("M{d} {u}A{r} {r} 0 1 1 {u} {u}");
            let stroke = Stroke {
                width: thick,
                ..Stroke::default()
            };
            c.stroke(parse(&path).as_ref(), &white, &stroke);
        }
        Picture::Globe => {
            c.scale = grid(1.0);
            globe(&mut c);
        }
        Picture::Land => {
            c.scale = grid(200.0);
            for d in LAND {
                c.fill(parse(d).as_ref(), &paint(alpha(0x4fd98e, 0.85)));
            }
        }
        Picture::Shade => {
            c.scale = grid(1.0);
            shade(&mut c);
        }
        Picture::Halo => {
            c.scale = grid(1.5);
            let blue = |a| alpha(0x4f8fd6, a);
            let glow = radial(
                (0.75, 0.75),
                0.75,
                &[
                    (0.55, blue(0.3)),
                    (0.72, blue(0.16)),
                    (0.86, blue(0.04)),
                    (1.0, blue(0.0)),
                ],
            );
            c.fill(circle(0.75, 0.75, 0.75).as_ref(), &glow);
        }
        Picture::Ring => {
            c.scale = Transform::identity();
            let r = width as f32 / 2.0;
            let mut stroke = Stroke {
                width: (width as f32 / 90.0).clamp(1.0, 2.0),
                ..Stroke::default()
            };
            stroke.dash = StrokeDash::new(vec![3.0 * stroke.width, 3.0 * stroke.width], 0.0);
            let edge = circle(r, r, r - stroke.width);
            c.stroke(edge.as_ref(), &paint(alpha(0xff9ba8, 0.45)), &stroke);
        }
        Picture::Shard(index) => {
            c.scale = grid(1.0);
            globe(&mut c);
            // Metade do mapa cabe em cima da Terra: ele tem o dobro da largura dela.
            c.scale = grid(100.0);
            for d in LAND {
                c.fill(parse(d).as_ref(), &paint(alpha(0x4fd98e, 0.85)));
            }
            c.scale = grid(1.0);
            shade(&mut c);
            let shards = crate::shards::all();
            let shard = shards.get(usize::from(index))?;
            let mut mask = Mask::new(width, height)?;
            let mut path = PathBuilder::new();
            for (i, p) in shard.points.iter().enumerate() {
                let (x, y) = (p.0 / 100.0, p.1 / 100.0);
                if i == 0 {
                    path.move_to(x, y);
                } else {
                    path.line_to(x, y);
                }
            }
            path.close();
            mask.fill_path(&path.finish()?, FillRule::Winding, true, c.scale);
            c.map.apply_mask(&mask);
            let mut disc = Mask::new(width, height)?;
            disc.fill_path(&circle(0.5, 0.5, 0.5)?, FillRule::Winding, true, c.scale);
            c.map.apply_mask(&disc);
        }
        Picture::Meteor => {
            c.scale = grid(1.0);
            let glow = [(0.3, alpha(0xff9b42, 0.8)), (1.0, alpha(0xff9b42, 0.0))];
            c.fill(
                circle(0.5, 0.5, 0.5).as_ref(),
                &radial((0.5, 0.5), 0.5, &glow),
            );
            let rock = [
                (0.0, rgb(0xffe3a8)),
                (0.45, rgb(0xff9b42)),
                (1.0, rgb(0x8a3a1a)),
            ];
            c.fill(
                circle(0.5, 0.5, 0.28).as_ref(),
                &radial((0.47, 0.53), 0.36, &rock),
            );
        }
        Picture::Trail => {
            // Sai do meio e vai pro lado de onde o meteoro veio.
            c.scale = grid(170.0).pre_translate(85.0, 85.0).pre_rotate(-38.0);
            let bar = PathBuilder::from_rect(tiny_skia::Rect::from_xywh(0.0, -7.5, 85.0, 15.0)?);
            let fade = tiny_skia::LinearGradient::new(
                Point::from_xy(0.0, 0.0),
                Point::from_xy(85.0, 0.0),
                vec![
                    GradientStop::new(0.0, alpha(0xffaa50, 0.9)),
                    GradientStop::new(1.0, alpha(0xffaa50, 0.0)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            )?;
            let fade = Paint {
                shader: fade,
                ..Paint::default()
            };
            c.fill(Some(&bar), &fade);
        }
        Picture::Flash => {
            c.scale = grid(1.0);
            let hot = [
                (0.0, tiny_skia::Color::WHITE),
                (0.3, rgb(0xffd27a)),
                (0.52, alpha(0xff6e32, 0.6)),
                (0.7, alpha(0xff6e32, 0.0)),
            ];
            c.fill(
                circle(0.5, 0.5, 0.5).as_ref(),
                &radial((0.5, 0.5), 0.5, &hot),
            );
        }
        Picture::Wave => {
            let r = width as f32 / 2.0;
            let stroke = Stroke {
                width: 2.0,
                ..Stroke::default()
            };
            c.stroke(circle(r, r, r - 1.0).as_ref(), &white, &stroke);
        }
        Picture::Block => c.map.fill(tiny_skia::Color::WHITE),
        Picture::Dashes => {
            c.scale = grid(112.0);
            let stroke = Stroke {
                width: 2.0,
                // 38 traços fecham a volta certinho.
                dash: tiny_skia::StrokeDash::new(vec![5.5, 3.597], 0.0),
                ..Stroke::default()
            };
            c.stroke(circle(56.0, 56.0, 55.0).as_ref(), &white, &stroke);
        }
    }
    Some(c.map)
}

/// A fruta. O ícone do app (`assets/app-icon.svg`) repete este desenho.
fn jambo(c: &mut Canvas) {
    c.line("M16 10.6V5.2", 0x9a5b33, 2.2);
    c.shape(
        "M16 9.6c4.9 0 8.2 3.7 8.2 8.9 0 5.4-3.6 9.5-8.2 9.5s-8.2-4.1-8.2-9.5c0-5.2 3.3-8.9 8.2-8.9Z",
        0xce1f4d,
    );
    c.shape("M20.48 10.87C22.81 12.37 24.2 15.12 24.2 18.5c0 5.4-3.6 9.5-8.2 9.5-1.84 0-3.52-.66-4.87-1.79.85.06 1.77.09 2.67.09 4.6 0 8.2-4.1 8.2-9.5 0-2.4-.5-4.4-1.52-5.93Z", 0xa3122e);
    c.line("M11.2 14.6c.9-1.6 2.2-2.4 3.6-2.6", 0xffc2cc, 1.6);
    c.shape("M16.8 5.4c1.5-2.1 4.2-2.6 5.8-2.1.1 2.1-1.6 4.3-3.8 4.7-1.4.3-2.3-.3-2.4-1.1-.1-.6.1-1.1.4-1.5Z", 0x4fd98e);
}

/// Um jambo estourado.
fn splat(c: &mut Canvas) {
    c.shape("M44 20c9-5 15 3 23 3 9 0 18-3 20 5 2 7-7 10-6 17 1 8 13 11 10 20-3 8-13 3-19 8-6 6-3 16-12 18-8 2-11-7-19-8-9 0-17 8-24 3-6-5 1-13-2-20-3-8-12-11-9-19 3-7 12-3 18-7 8-5 11-15 20-20Z", 0xce1f4d);
    c.shape("M42 33c8-5 14 1 21 1 7 1 13 2 12 9-1 6-6 8-6 14 0 7-4 11-11 11-7 1-11-4-18-4-7 1-13 0-13-7 0-6 5-8 7-13 1-5 3-8 8-11Z", 0xff5c7c);
    c.shape(
        "M30 44c6-7 15-8 20-3 1 6-4 13-11 14-6 0-10-5-9-11Z",
        0xfff2ef,
    );
    c.line("M30 44c-1 6 3 11 9 11 4 0 7-2 9-5", 0xa3122e, 3.0);
    c.shape("M58 56c7-3 14 0 15 6-3 6-11 8-16 4-3-3-2-8 1-10Z", 0xfff2ef);
    c.line("M57 66c5 4 13 2 16-4", 0xa3122e, 3.0);
    c.shape("M64 33c4-1 8 2 7 6-3 3-8 2-9-1-1-2 0-4 2-5Z", 0xfff2ef);
    c.shape("M44 64a5 4 0 1 0 10 0a5 4 0 1 0-10 0Z", 0x9a5b33);
    c.shape(
        "M70 17c3-9 12-13 19-12 1 9-5 17-14 18-4 0-6-3-5-6Z",
        0x4fd98e,
    );
    c.fill(circle(10.0, 30.0, 3.5).as_ref(), &paint(rgb(0xce1f4d)));
    c.fill(circle(93.0, 84.0, 4.5).as_ref(), &paint(rgb(0xce1f4d)));
    c.fill(circle(17.0, 90.0, 3.0).as_ref(), &paint(rgb(0xff5c7c)));
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let (sw, sh) = (w - 2.0 * r, h - 2.0 * r);
    parse(&format!(
        "M{} {y}h{sw}a{r} {r} 0 0 1 {r} {r}v{sh}a{r} {r} 0 0 1 -{r} {r}h-{sw}a{r} {r} 0 0 1 -{r} -{r}v-{sh}a{r} {r} 0 0 1 {r} -{r}Z",
        x + r
    ))
}

/// A cesta de palha.
fn wicker(c: &mut Canvas) -> Option<()> {
    let body = parse("M8 10h104l-11 38a8 8 0 0 1-7.7 6H26.7a8 8 0 0 1-7.7-6Z")?;
    c.fill(Some(&body), &paint(rgb(0x8a5a2e)));
    let mut inside = Mask::new(c.map.width(), c.map.height())?;
    inside.fill_path(&body, FillRule::Winding, true, c.scale);
    for row in 0..5 {
        for col in 0..8 {
            let (x, y) = (col as f32 * 16.0, row as f32 * 12.0);
            for (dx, dy, color) in [(0.8, 0.8, 0xc98f4e), (8.8, 6.8, 0xb87d40)] {
                let straw = rounded(x + dx, y + dy, 6.6, 4.6, 2.0)?;
                let color = paint(rgb(color));
                let mask = Some(&inside);
                c.map
                    .fill_path(&straw, &color, FillRule::Winding, c.scale, mask);
            }
        }
    }
    c.fill(
        rounded(3.0, 3.0, 114.0, 11.0, 5.5).as_ref(),
        &paint(rgb(0xd9a05c)),
    );
    let mut stitches = round(2.0);
    stitches.dash = StrokeDash::new(vec![7.0, 5.0], 0.0);
    c.stroke(
        parse("M12 8.5h96").as_ref(),
        &paint(rgb(0xa66f38)),
        &stitches,
    );
    Some(())
}

const LAND: [&str; 6] = [
    "M14 30c8-10 24-12 30-4 5 7-2 12 4 18 6 7 3 16-6 18-10 2-14-6-22-6-9 0-14-8-11-16 1-4 2-7 5-10Z",
    "M34 66c7-3 14 1 15 8 1 8-4 17-11 18-6 1-9-6-8-12 0-6 0-12 4-14Z",
    "M86 22c10-6 26-6 34 2 6 6 2 12 8 16 7 5 4 14-4 16-9 2-12 10-20 10-9 0-12-8-18-12-7-5-9-13-5-20 1-5 2-9 5-12Z",
    "M104 72c6-2 12 2 12 8 0 7-6 12-12 11-5-1-6-6-5-11 0-4 1-7 5-8Z",
    "M146 28c8-6 22-7 30 0 7 6 4 14 10 20 5 6 0 13-8 13-9 0-13 7-22 5-8-2-10-9-14-14-5-6-4-17 4-24Z",
    "M170 74c5-2 11 1 11 6 0 6-6 9-11 8-4-1-5-5-4-9 0-3 1-4 4-5Z",
];

fn globe(c: &mut Canvas) {
    let sea = [
        (0.0, rgb(0x3f8fd6)),
        (0.6, rgb(0x1d4f8f)),
        (1.0, rgb(0x0d2547)),
    ];
    // Até o canto mais longe, como o `radial-gradient` do CSS.
    let reach = 0.65_f32.hypot(0.7);
    c.fill(
        circle(0.5, 0.5, 0.5).as_ref(),
        &radial((0.35, 0.3), reach, &sea),
    );
}

fn shade(c: &mut Canvas) {
    let disc = circle(0.5, 0.5, 0.5);
    let light = |a| alpha(0xffffff, a);
    let reach = 0.68_f32.hypot(0.72);
    c.fill(
        disc.as_ref(),
        &radial(
            (0.32, 0.28),
            reach,
            &[(0.0, light(0.35)), (0.38, light(0.0))],
        ),
    );
    let dark = |a| alpha(0x060305, a);
    c.fill(
        disc.as_ref(),
        &radial(
            (0.5, 0.5),
            0.5_f32.hypot(0.5),
            &[(0.52, dark(0.0)), (1.0, dark(0.75))],
        ),
    );
}

// ——— Caminhos de SVG ———

struct Numbers<'a> {
    text: &'a [u8],
    at: usize,
}

impl Numbers<'_> {
    fn skip(&mut self) {
        while matches!(self.text.get(self.at), Some(b' ' | b',' | b'\n')) {
            self.at += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.text.get(self.at)?;
        c.is_ascii_alphabetic().then(|| {
            self.at += 1;
            c
        })
    }

    fn next(&mut self) -> Option<f32> {
        self.skip();
        let start = self.at;
        let mut dot = false;
        while let Some(c) = self.text.get(self.at) {
            match c {
                b'-' if self.at == start => {}
                b'.' if !dot => dot = true,
                b'0'..=b'9' => {}
                _ => break,
            }
            self.at += 1;
        }
        std::str::from_utf8(&self.text[start..self.at])
            .ok()?
            .parse()
            .ok()
    }
}

/// Lê o `d` de um `<path>`. `None` se houver algo que este leitor não conhece.
fn parse(d: &str) -> Option<Path> {
    let mut n = Numbers {
        text: d.as_bytes(),
        at: 0,
    };
    let mut path = PathBuilder::new();
    let (mut x, mut y) = (0.0_f32, 0.0_f32);
    let mut start = (0.0, 0.0);
    // O segundo ponto de controle da curva anterior, pro `s`.
    let mut control: Option<(f32, f32)> = None;
    let mut last = None;
    loop {
        let command = match n.command() {
            Some(c) => c,
            None if n.at >= n.text.len() => break,
            // Os números continuam o comando de antes. Depois de um "mova", são linhas.
            None => match last? {
                b'M' => b'L',
                b'm' => b'l',
                c => c,
            },
        };
        last = Some(command);
        let (ox, oy) = if command.is_ascii_lowercase() {
            (x, y)
        } else {
            (0.0, 0.0)
        };
        let mut curve = None;
        match command.to_ascii_uppercase() {
            b'M' => {
                (x, y) = (ox + n.next()?, oy + n.next()?);
                start = (x, y);
                path.move_to(x, y);
            }
            b'L' => {
                (x, y) = (ox + n.next()?, oy + n.next()?);
                path.line_to(x, y);
            }
            b'H' => {
                x = ox + n.next()?;
                path.line_to(x, y);
            }
            b'V' => {
                y = oy + n.next()?;
                path.line_to(x, y);
            }
            b'C' | b'S' => {
                let first = if command.eq_ignore_ascii_case(&b'c') {
                    (ox + n.next()?, oy + n.next()?)
                } else {
                    control.map_or((x, y), |(cx, cy)| (2.0 * x - cx, 2.0 * y - cy))
                };
                let second = (ox + n.next()?, oy + n.next()?);
                (x, y) = (ox + n.next()?, oy + n.next()?);
                path.cubic_to(first.0, first.1, second.0, second.1, x, y);
                curve = Some(second);
            }
            b'A' => {
                let radii = (n.next()?, n.next()?);
                let turn = n.next()?;
                let (large, sweep) = (n.next()? != 0.0, n.next()? != 0.0);
                let to = (ox + n.next()?, oy + n.next()?);
                arc(&mut path, (x, y), radii, turn, large, sweep, to);
                (x, y) = to;
            }
            b'Z' => {
                path.close();
                (x, y) = start;
            }
            _ => return None,
        }
        control = curve;
    }
    path.finish()
}

/// Um arco de elipse em curvas, pela conta do anexo B.2.4 do SVG.
fn arc(
    path: &mut PathBuilder,
    from: (f32, f32),
    radii: (f32, f32),
    turn: f32,
    large: bool,
    sweep: bool,
    to: (f32, f32),
) {
    let (mut rx, mut ry) = (radii.0.abs(), radii.1.abs());
    if from == to {
        return;
    }
    if rx == 0.0 || ry == 0.0 {
        return path.line_to(to.0, to.1);
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let (hx, hy) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let (px, py) = (cos * hx + sin * hy, -sin * hx + cos * hy);
    let over = (px / rx).powi(2) + (py / ry).powi(2);
    if over > 1.0 {
        rx *= over.sqrt();
        ry *= over.sqrt();
    }
    let den = (rx * py).powi(2) + (ry * px).powi(2);
    let mut k = (((rx * ry).powi(2) - den) / den).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let (cx, cy) = (k * rx * py / ry, -k * ry * px / rx);
    let center = (
        cos * cx - sin * cy + (from.0 + to.0) / 2.0,
        sin * cx + cos * cy + (from.1 + to.1) / 2.0,
    );
    let begin = ((py - cy) / ry).atan2((px - cx) / rx);
    let mut sweep_by = ((-py - cy) / ry).atan2((-px - cx) / rx) - begin;
    let whole = std::f32::consts::TAU;
    if sweep && sweep_by < 0.0 {
        sweep_by += whole;
    } else if !sweep && sweep_by > 0.0 {
        sweep_by -= whole;
    }
    let parts = (sweep_by.abs() / std::f32::consts::FRAC_PI_2)
        .ceil()
        .max(1.0);
    let step = sweep_by / parts;
    let pull = 4.0 / 3.0 * (step / 4.0).tan();
    let place = |ux: f32, uy: f32| {
        (
            center.0 + cos * rx * ux - sin * ry * uy,
            center.1 + sin * rx * ux + cos * ry * uy,
        )
    };
    for i in 0..parts as u32 {
        let a = begin + step * i as f32;
        let ((s0, c0), (s1, c1)) = (a.sin_cos(), (a + step).sin_cos());
        let one = place(c0 - pull * s0, s0 + pull * c0);
        let two = place(c1 + pull * s1, s1 - pull * c1);
        let end = place(c1, s1);
        path.cubic_to(one.0, one.1, two.0, two.1, end.0, end.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covered(map: &Pixmap) -> f32 {
        let painted = map.pixels().iter().filter(|p| p.alpha() > 0).count();
        painted as f32 / map.pixels().len() as f32
    }

    #[test]
    fn todo_icone_vira_desenho_e_cabe_na_grade() {
        for icon in Icon::ALL {
            let (path, _) = icon.path();
            let bounds = parse(path).unwrap_or_else(|| panic!("{icon:?}")).bounds();
            assert!(
                bounds.left() >= 0.5 && bounds.top() >= 0.5,
                "{icon:?} {bounds:?}"
            );
            assert!(
                bounds.right() <= 23.5 && bounds.bottom() <= 23.5,
                "{icon:?} {bounds:?}"
            );
            let map = draw(Picture::Icon(icon), 20, 20).unwrap();
            assert!(covered(&map) > 0.05, "{icon:?}");
        }
    }

    #[test]
    fn todo_desenho_sai_e_tamanho_que_nao_serve_nao_quebra() {
        let shards = (0..16).map(Picture::Shard);
        let all = [
            Picture::Jambo,
            Picture::Splat,
            Picture::Wicker,
            Picture::Spin(14),
            Picture::Globe,
            Picture::Land,
            Picture::Shade,
            Picture::Halo,
            Picture::Ring,
            Picture::Meteor,
            Picture::Trail,
            Picture::Flash,
            Picture::Wave,
            Picture::Block,
            Picture::Dashes,
        ];
        for picture in all.into_iter().chain(shards) {
            let map = draw(picture, 64, height_for(picture, 64.0) as u32).unwrap();
            assert!(covered(&map) > 0.01, "{picture:?}");
            assert!(draw(picture, 0, 10).is_none(), "{picture:?}");
            let _ = draw(picture, 1, 1);
        }
        assert!(draw(Picture::Shard(200), 10, 10).is_none());
    }

    #[test]
    fn um_arco_chega_onde_disse_e_uma_volta_fica_redonda() {
        let path = parse("M7 9a2 2 0 1 0 4 0a2 2 0 1 0-4 0").unwrap();
        let b = path.bounds();
        for (got, want) in [
            (b.left(), 7.0),
            (b.right(), 11.0),
            (b.top(), 7.0),
            (b.bottom(), 11.0),
        ] {
            assert!((got - want).abs() < 0.02, "{b:?}");
        }
    }

    #[test]
    fn caminho_que_nao_se_entende_nao_vira_desenho() {
        for bad in ["", "M1", "Q1 2 3 4", "5 5", "M1 1 T2 2"] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }
}
