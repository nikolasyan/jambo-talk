//! Dentro do canal: um quadro por pessoa e um por tela compartilhada, e os controles.
//!
//! Clicar num quadro abre o modo expandido: as colunas somem e o quadro escolhido fica
//! grande, com os outros numa faixa embaixo.

use iced::{
    widget::{column, container, hover, responsive, row, scrollable, space, stack},
    Alignment, Length, Padding, Size,
};
use jambo_app::{
    problems::{ProblemId, ProblemText},
    settings::{Quality, VideoPreset, VoiceMode, MAX_VOLUME, VOLUME_STEP},
    texts,
    tiles::{cell_size, Tile},
    Action, App, LinkFailure, LinkState, Pause, SoundOf, Video,
};
use jambo_core::MemberView;

use super::{
    channels::{basket, ears, face, volume_of},
    parts::*,
};
use crate::{
    art::Icon,
    gpu::video::{video, Fit},
    jambos::{tile_key, CALL, TILE as TILE_KEY},
    theme::{self, *},
    ui::{Local, Menu, Message, Ui},
    widgets::{
        anchor::Place, icon, loader::loader, scene::Scene, spot::Spot, wiggle::Wiggle, Anchor,
        Face, Line, Press, Range,
    },
};

/// Entre as telas divididas e entre os quadros da faixa.
const GAP: f32 = 12.0;
/// Entre os quadros fora do modo expandido.
const TILE_GAP: f32 = 16.0;
const TILE_MARGIN: f32 = 24.0;
const STRIP: f32 = 132.0;
/// As listas de quadros que rolam, em `Places`.
const LIST: &str = "tiles";
const STRIP_LIST: &str = "strip";

/// Onde o quadro está.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Look {
    Normal,
    /// Em destaque no modo expandido: enche o espaço.
    Big,
    /// Na faixa de baixo.
    Strip,
}

pub fn call<'a>(ui: &'a Ui, app: &'a App) -> El<'a> {
    let expanded = app.expanded();
    let stage = app.stage();
    let main = if stage.is_empty() {
        tiles(ui, app)
    } else {
        big(ui, app, stage)
    };
    let mut all = column![main].align_x(Alignment::Center);

    if app.prefs().voice_mode == VoiceMode::Apertar && !app.call.muted() {
        all = all.push(push_to_talk(app));
    }
    let channel = app.selected();
    if app.in_channel(channel).len() == 1 && !expanded {
        let text = format!(
            "Só você por aqui. Quem entrar no {} vai aparecer aqui na hora.",
            app.channel_name(channel)
        );
        all = all.push(line(theme::body(text, 14.0).color(MUTED)));
    }
    if let Some(error) = &app.call.error {
        all = all.push(line(theme::body(error.as_str(), 14.0).color(PINK_SOFT)));
    }
    if let Some(note) = app.call.screen_note {
        all = all.push(screen_note(note));
    }
    let options = view_options(app);
    if !expanded {
        all = all.push(
            options
                .map(|options| container(row(options).spacing(8)).padding(Padding::ZERO.top(10))),
        );
        return framed(ui, app, all.push(controls(ui, app)).into());
    }
    let corner = options.map(|options| {
        container(column(options).spacing(6))
            .padding(Padding::ZERO.left(16).bottom(10))
            .align_left(Length::Fill)
            .align_bottom(Length::Fill)
    });
    // Do lado dos controles, sem cobrir a imagem.
    let basket = app.basket_shown().then(|| {
        container(basket(ui))
            .padding(Padding::ZERO.right(16))
            .align_right(Length::Fill)
            .align_bottom(Length::Fill)
    });
    let all = stack![all.push(controls(ui, app)), opt(corner), opt(basket)];
    framed(ui, app, all.into())
}

/// Com o fundo animado e os jambos que erraram atrás de tudo.
fn framed<'a>(ui: &'a Ui, app: &'a App, content: El<'a>) -> El<'a> {
    let void = app.prefs().jambos && ui.jambos.falling();
    let void = void.then(|| Scene::new(|bounds, now| ui.jambos.void(bounds, now), !ui.still()));
    let all = stack![ground(ui, app), opt(void), content]
        .width(Length::Fill)
        .height(Length::Fill);
    Spot::new(all, CALL.into(), ui.places.clone(), None)
        .around(TILE_KEY)
        .into()
}

fn line<'a>(text: theme::Text<'a>) -> El<'a> {
    container(text.align_x(Alignment::Center))
        .center_x(Length::Fill)
        .padding(Padding::from([0.0, 16.0]).bottom(8))
        .into()
}

fn push_to_talk(app: &App) -> El<'_> {
    let down = app.call.ptt_down;
    let (text, color, back) = if down {
        ("Falando…".to_owned(), LEAF, LEAF_BG)
    } else {
        let key = texts::shortcut_label(&app.prefs().ptt_key);
        (format!("Segure {key} pra falar"), MUTED, RAISED)
    };
    let badge = container(theme::semi(text, 13.0).color(color))
        .padding(sides(4.0, 12.0))
        .style(surface(back, None, PILL));
    container(badge).padding(Padding::ZERO.bottom(8)).into()
}

fn screen_note(note: &str) -> El<'_> {
    let close = icon_button(Icon::X, 14.0, 26.0, MUTED);
    let close = close.on_press(Message::from(Action::DismissScreenNote));
    let text = theme::body(note, 13.0).color(INK_SOFT);
    let line = row![container(text).max_width(580), tip(close, "Fechar aviso")]
        .spacing(10)
        .align_y(Alignment::Center);
    let note = container(line)
        .padding(Padding::new(8.0).left(14))
        .style(surface(RAISED, None, 10.0));
    container(note)
        .padding(Padding::from([0.0, 16.0]).bottom(8))
        .into()
}

fn view_options(app: &App) -> Option<Vec<El<'_>>> {
    let option = |on: bool, shape, label, about, action: Action| {
        let label = Line::new(label, 13.0).font(SEMI);
        let label = with_icon(shape, 15.0, 8.0, label);
        let face = if on {
            Face::new(LEAF_BG, PILL).text(LEAF)
        } else {
            Face::new(BG, PILL).line(LINE).text(INK_SOFT)
        };
        let button = Press::new(label, face)
            .height(30.0)
            .padding(sides(0.0, 14.0))
            .on_press(Message::from(action));
        tip(button, about)
    };
    let mut all = Vec::new();
    if app.can_divide() {
        all.push(option(
            app.divided(),
            Icon::Grid,
            "Dividir telas",
            "Todas as telas do mesmo tamanho. Clique numa tela pra dar destaque só a ela.",
            Action::ToggleDivided,
        ));
    }
    if app.can_hide_idle() {
        all.push(option(
            app.saved().only_sharing,
            Icon::EyeOff,
            "Só quem compartilha",
            "Esconde o quadro de quem está sem câmera e sem tela",
            Action::ToggleOnlySharing,
        ));
    }
    (!all.is_empty()).then_some(all)
}

// ——— Quadros ———

/// O tamanho de cada quadro, em linhas, como o `flex-wrap` da v0.1.3: cada um tem um
/// tamanho de base e cresce até o máximo, e os da mesma linha ficam da altura do maior.
fn arrange(screens: &[bool], width: f32) -> Vec<Vec<Size>> {
    let limits = |screen: bool| {
        if screen {
            (480.0, 640.0)
        } else {
            (300.0, 360.0)
        }
    };
    let mut rows: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut used = 0.0;
    for screen in screens {
        let (base, max) = limits(*screen);
        match rows.last_mut() {
            Some(row) if used + TILE_GAP + base <= width => {
                used += TILE_GAP + base;
                row.push((base, max));
            }
            _ => {
                used = base;
                rows.push(vec![(base, max)]);
            }
        }
    }
    let grown = rows.into_iter().map(|row| {
        let room = width - TILE_GAP * (row.len() - 1) as f32;
        // Quem chega no máximo devolve a sobra pros outros. Sozinho numa linha estreita,
        // encolhe.
        let mut sizes: Vec<Option<f32>> = vec![None; row.len()];
        loop {
            let fixed: f32 = sizes.iter().flatten().sum();
            let open: Vec<usize> = (0..row.len()).filter(|i| sizes[*i].is_none()).collect();
            if open.is_empty() {
                break;
            }
            let base: f32 = open.iter().map(|i| row[*i].0).sum();
            let extra = (room - fixed - base) / open.len() as f32;
            let full: Vec<usize> = open
                .iter()
                .copied()
                .filter(|i| row[*i].0 + extra >= row[*i].1)
                .collect();
            let settle = if full.is_empty() { &open } else { &full };
            for i in settle {
                sizes[*i] = Some((row[*i].0 + extra).min(row[*i].1).max(0.0));
            }
        }
        let widths: Vec<f32> = sizes.into_iter().flatten().map(f32::floor).collect();
        let tallest = widths.iter().fold(0.0, |max: f32, w| max.max(w / 1.6));
        let size = |w| Size::new(w, tallest.floor());
        widths.into_iter().map(size).collect()
    });
    grown.collect()
}

fn tiles<'a>(ui: &'a Ui, app: &'a App) -> El<'a> {
    let content = responsive(move |space: Size| {
        let tiles = app.tiles();
        let screens: Vec<bool> = tiles.iter().map(|t| t.key.kind == Video::Screen).collect();
        let sizes = arrange(&screens, space.width - TILE_MARGIN * 2.0);
        let mut tiles = tiles.into_iter();
        let rows = sizes.into_iter().map(|sizes| {
            let row_tiles = sizes.into_iter().filter_map(|size| {
                let tile = frame(ui, app, tiles.next()?, Look::Normal, size);
                Some(tile)
            });
            row(row_tiles.collect::<Vec<_>>()).spacing(TILE_GAP).into()
        });
        let all = column(rows.collect::<Vec<_>>())
            .spacing(TILE_GAP)
            .align_x(Alignment::Center);
        let all = container(all).center_x(Length::Fill).padding(TILE_MARGIN);
        scroll(middle(space.height, all))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    });
    Spot::new(content, LIST.into(), ui.places.clone(), None).into()
}

fn big<'a>(ui: &'a Ui, app: &'a App, stage: Vec<Tile>) -> El<'a> {
    let strip = app.strip();
    let open = app.saved().strip_open && !strip.is_empty();
    let count = stage.len();
    let area = responsive(move |space: Size| {
        let (w, h) = cell_size(count, space.width, space.height, GAP);
        let per_row = ((space.width + GAP) / (w + GAP)).floor().max(1.0) as usize;
        let mut cells: Vec<El<'a>> = stage
            .iter()
            .map(|t| frame(ui, app, t.clone(), Look::Big, Size::new(w, h)))
            .collect();
        let mut rows = column![].spacing(GAP).align_x(Alignment::Center);
        while !cells.is_empty() {
            let rest = cells.split_off(cells.len().min(per_row));
            rows = rows.push(row(std::mem::replace(&mut cells, rest)).spacing(GAP));
        }
        container(rows).center(Length::Fill).into()
    });
    let photos = app.photos();
    let people = (!strip.is_empty() || !photos.is_empty()).then(|| {
        let people = photos.into_iter().map(|m| {
            let has_tile = strip.iter().any(|t| t.key.id == m.id);
            person(ui, app, m, has_tile)
        });
        let mut line = row(people).spacing(2).align_y(Alignment::Center);
        line = line.push((!strip.is_empty()).then(|| container(strip_toggle(open)).padding(4)));
        let line = container(line.wrap())
            .padding(2)
            .max_width(620)
            .style(surface(fade(BG, 0.72), None, 26.0));
        container(line)
            .align_right(Length::Fill)
            .align_bottom(Length::Fill)
            .padding(Padding::ZERO.right(12).bottom(12))
    });
    let stage = container(stack![area, opt(people)])
        .padding(Padding::new(16.0).bottom(8))
        .height(Length::Fill);
    let bottom = open.then(|| {
        let height = STRIP - 16.0;
        let size = Size::new((height * 1.6).floor(), height);
        let tiles = strip
            .into_iter()
            .map(|t| frame(ui, app, t, Look::Strip, size));
        let tiles = container(row(tiles).spacing(GAP)).padding(sides(8.0, 16.0));
        let bar = scrollable::Scrollbar::new().width(8).scroller_width(5);
        let tiles = scrollable(tiles)
            .direction(scrollable::Direction::Horizontal(bar))
            .style(theme::scroll_style)
            .width(Length::Fill)
            .height(STRIP);
        Spot::new(tiles, STRIP_LIST.into(), ui.places.clone(), None)
    });
    column![stage, opt(bottom)].height(Length::Fill).into()
}

fn strip_toggle<'a>(open: bool) -> El<'a> {
    let (shape, about) = if open {
        (Icon::ChevronDown, "Deixar só as fotos por cima da imagem")
    } else {
        (Icon::ChevronUp, "Mostrar os quadros")
    };
    let label = open.then(|| Line::new("Minimizar quadros", 13.0).font(BOLD));
    let content = row![icon(shape, 20.0, None)]
        .push(label)
        .spacing(6)
        .align_y(Alignment::Center);
    let face = Face::new(RAISED, PILL).text(INK).hover(SELECTED);
    let padding = if open {
        Padding::ZERO.left(10).right(16)
    } else {
        Padding::from([0.0, 8.0])
    };
    let button = Press::new(content, face)
        .height(36.0)
        .padding(padding)
        .on_press(Message::from(Action::ToggleStrip));
    tip(button, about)
}

/// A foto de alguém por cima do quadro grande.
fn person<'a>(ui: &'a Ui, app: &'a App, m: &'a MemberView, has_tile: bool) -> El<'a> {
    /// A foto, de 36, e 4 pra cada lado: as marcas passam da borda dela.
    const BOX: f32 = 44.0;
    let linking = !m.is_me && !app.call.links.get(&m.id).is_some_and(|l| l.is_up());
    let speaking = app.call.speaking.contains(&m.id);
    let picture = face(ui, m, 36.0).speaking(speaking).ground(BG);
    let picture = picture.opacity(if linking { 0.45 } else { 1.0 });
    let muted = (!m.mic).then(|| {
        let badge = container(icon(Icon::MicOff, 11.0, PINK_SOFT))
            .padding(3)
            .style(surface(MUTE_BG, None, PILL));
        container(badge).align_right(BOX).align_bottom(BOX)
    });
    let on_air = m.screen.then(|| {
        let badge = container(space().width(11).height(11)).style(move |_| container::Style {
            background: Some(JAMBO.into()),
            border: border(BG, 2.0, PILL),
            ..container::Style::default()
        });
        container(badge)
            .padding(Padding::ZERO.top(1).right(1))
            .align_right(BOX)
    });
    let picture = stack![container(picture).center(BOX), opt(muted), opt(on_air)];
    let mut about = if m.is_me { "Você" } else { &m.name }.to_owned();
    if linking {
        about += " · conectando…";
    }
    if !m.mic {
        about += " · microfone desligado";
    }
    let id = m.id.clone();
    let button = Press::new(picture, Face::bare(PILL).off(1.0))
        .on_press(has_tile.then(|| Message::from(Action::OpenPerson(id))));
    tip(volume_of(button, m, SoundOf::Voice), about)
}

/// Um selo escuro em cima do quadro.
fn badge<'a>(content: impl Into<El<'a>>) -> container::Container<'a, Message> {
    container(content)
        .padding(sides(4.0, 10.0))
        .style(surface(BG, None, PILL))
}

fn frame<'a>(ui: &'a Ui, app: &'a App, tile: Tile, look: Look, size: Size) -> El<'a> {
    let Some(m) = app.members.iter().find(|m| m.id == tile.key.id) else {
        return space().width(size.width).height(size.height).into();
    };
    let (big, screen) = (look == Look::Big, tile.key.kind == Video::Screen);
    let kind = tile.key.kind;

    // O que enche o quadro.
    let muted = |text: &'a str| -> El<'a> { theme::body(text, 14.0).color(MUTED).into() };
    let on = if screen { m.screen } else { m.cam };
    let inside: El<'a> = if let Some(problem) = paused(app, &tile) {
        let ProblemText {
            title, why, fix, ..
        } = problem.text();
        notice(title, [why, fix], look)
    } else if on && !tile.held && app.call.is_unreadable(&m.id, kind) {
        let text = ProblemId::PictureUnreadable.text();
        notice("Não consigo mostrar esta imagem", [text.why, ""], look)
    } else if tile.picture {
        let fit = if screen || big {
            Fit::Contain
        } else {
            Fit::Cover
        };
        match ui.slot_of(&tile.key) {
            Some(slot) => video(slot, fit)
                .mirror(!screen && tile.is_me)
                .radius(12.0)
                .into(),
            None => space().into(),
        }
    } else if screen && tile.held {
        let shape = icon(Icon::Monitor, if big { 48.0 } else { 32.0 }, None);
        let text = theme::semi("Clique pra ver a tela", 14.0);
        container(column![shape, text].spacing(10).align_x(Alignment::Center))
            .style(|_| container::Style {
                text_color: Some(INK_SOFT),
                ..container::Style::default()
            })
            .into()
    } else if screen {
        muted("Carregando a tela…")
    } else {
        let side = match look {
            Look::Big => 120.0,
            Look::Normal => 88.0,
            // Na faixa, o de 88 encostaria no nome.
            Look::Strip => 64.0,
        };
        let speaking = app.call.speaking.contains(&m.id);
        // O quadro já tem o próprio contorno de quem fala.
        face(ui, m, side).playing(speaking).ground(TILE).into()
    };
    let link = app.call.links.get(&m.id);
    let linking = !tile.is_me && !screen && !link.is_some_and(|l| l.is_up());
    let state = link.filter(|_| !tile.is_me).map(|l| l.state);
    let failed = match state {
        Some(LinkState::Failed(LinkFailure::OpenElsewhere)) => Some("No seu outro PC"),
        Some(LinkState::Failed(_)) => Some("Não conectou · tentando de novo"),
        Some(LinkState::NeedsUpdate) => Some("Precisa atualizar o app"),
        Some(LinkState::MineIsOld) => Some("Atualize o seu app"),
        _ => None,
    };
    let inside: El<'a> = if linking && failed.is_none() {
        let attempts = link.map_or(0, |l| l.attempts);
        let label = if attempts > 0 {
            format!("Tentando de novo ({attempts})…")
        } else {
            "Conectando…".into()
        };
        let size = match look {
            Look::Big => 72.0,
            _ => 44.0,
        };
        loader(size, label, app.prefs().fancy_loader, ui.still())
    } else {
        inside
    };

    let speaking = tile.voice && app.call.speaking.contains(&m.id);
    let color = if speaking { LEAF } else { TILE };
    let of = if screen && app.call.has_screen_sound(&m.id) {
        SoundOf::Screen
    } else {
        SoundOf::Voice
    };
    let button = Press::new(
        container(inside).center(Length::Fill),
        Face::new(TILE, 14.0).line(color),
    )
    .border(2.0)
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(2)
    .on_press(Message::from(Action::OpenTile(tile.key.clone())));
    let button = volume_of(button, m, of);

    let others = tile.picture && !tile.is_me;
    let mut layers = vec![button.into()];
    layers.push(opt(screen.then(|| {
        let top = row![live(11.0, 8.0, 6.0)]
            .push(viewers(ui, app, m, big))
            .spacing(8)
            .align_y(Alignment::Center);
        container(top).padding(12)
    })));
    layers.push(opt(corner_badge(&tile, failed).map(top_right)));
    let sound = (others && screen)
        .then(|| sound(ui, app, m, &tile, look))
        .flatten();
    let has_sound = sound.is_some();
    let reserved = match look {
        Look::Big => 24.0,
        _ if !has_sound => 24.0,
        Look::Strip => 60.0,
        Look::Normal => 140.0,
    };
    let name = tag(app, m, &tile);
    let name = container(name).max_width((size.width - reserved).max(40.0));
    layers.push(
        container(name)
            .padding(12)
            .align_left(Length::Fill)
            .align_bottom(Length::Fill)
            .into(),
    );
    layers.push(opt(sound.map(|sound| {
        let place = container(sound).padding(12).align_right(Length::Fill);
        // Em destaque, o pé do quadro é das fotos e do botão da faixa.
        if big {
            place.align_top(Length::Fill)
        } else {
            place.align_bottom(Length::Fill)
        }
    })));
    let splashed = app.prefs().jambos && ui.jambos.splashed(&m.id, kind);
    layers.push(opt(splashed.then(|| {
        let still = ui.still();
        let draw = move |bounds, now| ui.jambos.splats((&m.id, kind), bounds, still, now);
        Scene::new(draw, !still)
    })));
    let all: El<'a> = stack(layers).width(size.width).height(size.height).into();

    let all = if others {
        let label = with_icon(
            Icon::X,
            14.0,
            6.0,
            Line::new("Parar de ver", 12.0).font(SEMI),
        );
        let id = m.id.clone();
        let stop = Press::new(label, Face::new(BG, PILL).text(INK_SOFT))
            .padding(sides(4.0, 10.0))
            .on_press(Message::from(Action::Watch {
                id,
                kind,
                on: false,
            }));
        let top = if big && has_sound { 52.0 } else { 12.0 };
        let stop = container(stop)
            .padding(Padding::ZERO.top(top).right(12))
            .align_right(size.width);
        hover(all, stop)
    } else {
        all
    };
    let shake = ui.jambos.shake(&m.id, kind).filter(|_| !ui.still());
    let spot = Spot::new(all, tile_key(&m.id, kind), ui.places.clone(), shake);
    match look {
        Look::Normal => spot.within(LIST).into(),
        Look::Strip => spot.within(STRIP_LIST).into(),
        Look::Big => spot.into(),
    }
}

/// Por que a sua própria imagem está parada, se está.
fn paused(app: &App, tile: &Tile) -> Option<ProblemId> {
    let capture = match tile.key.kind {
        Video::Screen => &app.call.screen,
        Video::Cam => &app.call.cam,
    };
    let why = capture.paused().filter(|_| tile.is_me)?;
    Some(match why {
        Pause::Minimized => ProblemId::ScreenMinimized,
        Pause::ExclusiveGame => ProblemId::ScreenExclusive,
        Pause::Blocked => ProblemId::ScreenBlocked,
    })
}

/// Um recado no lugar da imagem. Na faixa só cabe o título; o resto está no aviso.
fn notice<'a>(title: &'a str, more: [&'a str; 2], look: Look) -> El<'a> {
    let center = Alignment::Center;
    let mut all = column![theme::semi(title, 14.0).align_x(center)]
        .spacing(6)
        .max_width(420)
        .align_x(center);
    if look != Look::Strip {
        for text in more.into_iter().filter(|text| !text.is_empty()) {
            all = all.push(theme::body(text, 12.5).color(MUTED).align_x(center));
        }
    }
    // O pé é do nome.
    container(all)
        .padding(Padding::from([0.0, 16.0]).bottom(28))
        .into()
}

fn top_right(content: El<'_>) -> container::Container<'_, Message> {
    container(content).padding(12).align_right(Length::Fill)
}

fn corner_badge<'a>(tile: &Tile, failed: Option<&'a str>) -> Option<El<'a>> {
    if let Some(why) = failed {
        let text = theme::semi(why, 12.0);
        return Some(badge(text.color(PINK_SOFT)).into());
    }
    (tile.held && tile.key.kind == Video::Cam).then(|| {
        let line = row![
            icon(Icon::Camera, 14.0, INK_SOFT),
            theme::semi("Clique pra ver", 12.0).color(INK_SOFT)
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        badge(line).into()
    })
}

/// Quem está vendo essa tela.
fn viewers<'a>(ui: &'a Ui, app: &'a App, m: &'a MemberView, big: bool) -> Option<El<'a>> {
    /// Fotos que cabem no quadro; o resto vira número.
    const MAX_FACES: usize = 5;
    let all = app.viewers_of(&m.id);
    if all.is_empty() {
        return None;
    }
    let names: Vec<&str> = all
        .iter()
        .map(|m| if m.is_me { "você" } else { &m.name })
        .collect();
    let mut line = row![
        icon(Icon::Eye, 14.0, INK_SOFT),
        Line::new(all.len().to_string(), 12.0)
            .font(BOLD)
            .color(INK_SOFT)
    ]
    .spacing(5)
    .align_y(Alignment::Center);
    if big {
        for m in all.iter().take(MAX_FACES) {
            line = line.push(face(ui, m, 20.0).ground(BG));
        }
    }
    let line = container(line)
        .height(26)
        .padding(sides(0.0, 9.0))
        .align_y(Alignment::Center)
        .style(surface(BG, None, PILL));
    let about = format!("Assistindo: {}", names.join(", "));
    Some(tip(line, about))
}

/// O nome, no pé do quadro.
fn tag<'a>(app: &'a App, m: &'a MemberView, tile: &Tile) -> El<'a> {
    let screen = tile.key.kind == Video::Screen;
    let name = match (screen, m.is_me) {
        (true, true) if app.call.my_screen_has_sound() => "Tela de você · com som".into(),
        (true, true) => "Tela de você · sem som".into(),
        (true, false) => format!("Tela de {}", m.name),
        (false, true) => "Você".to_owned(),
        (false, false) => m.name.clone(),
    };
    let muted = tile.voice && !m.mic;
    let line = row![Line::new(name, 13.0).font(SEMI).color(INK)]
        .push(muted.then(|| icon(Icon::MicOff, 14.0, PINK_SOFT)))
        .spacing(6)
        .align_y(Alignment::Center);
    container(line)
        .padding(sides(5.0, 10.0))
        .style(surface(BG, None, 6.0))
        .into()
}

/// O que dizer do som da tela de alguém: só quando não dá pra ouvir. O volume fica no botão direito.
fn sound<'a>(ui: &Ui, app: &App, m: &'a MemberView, tile: &Tile, look: Look) -> Option<El<'a>> {
    let (text, color, about) = if !app.call.has_screen_sound(&m.id) {
        if !ui.no_sound(app, &tile.key) {
            return None;
        }
        let about = format!("{} está compartilhando a tela sem som", m.name);
        ("Sem som", INK_SOFT, about)
    } else if app.saved().live_volume_of(&m.id) <= 0.0 {
        let about = "Você silenciou esta tela. Botão direito nela pra ligar o som".to_owned();
        ("Silenciada", PINK_SOFT, about)
    } else {
        return None;
    };
    let line = row![icon(Icon::VolumeOff, 14.0, color)]
        .push((look != Look::Strip).then(|| theme::semi(text, 12.0).color(color)))
        .spacing(6)
        .align_y(Alignment::Center);
    Some(tip(badge(line), about))
}

/// O controle de volume de alguém, de 0 a 400%.
pub fn volume_range<'a>(id: &'a str, of: SoundOf, percent: f32) -> Range<'a, Message> {
    let set = move |percent: f32| {
        let (id, volume) = (id.to_owned(), percent / 100.0);
        Action::SetVolume { id, of, volume }.into()
    };
    let range = Range::new((0.0, MAX_VOLUME * 100.0), VOLUME_STEP as f32, percent, set);
    match of {
        SoundOf::Screen => range.on_grab(Action::GrabVolume(id.to_owned()).into()),
        SoundOf::Voice => range,
    }
}

// ——— Controles ———

fn control<'a>(
    shape: Icon,
    look: (iced::Color, iced::Color),
    radius: impl Into<iced::border::Radius>,
) -> Press<'a, Message> {
    let (back, color) = look;
    Press::new(icon(shape, 22.0, None), Face::new(back, radius).text(color))
        .width(52.0)
        .height(52.0)
}

const PLAIN: (iced::Color, iced::Color) = (RAISED, INK);
const OFF: (iced::Color, iced::Color) = (MUTE_BG, PINK_SOFT);
const ON: (iced::Color, iced::Color) = (LEAF_BG, LEAF);

fn controls<'a>(ui: &'a Ui, app: &'a App) -> El<'a> {
    let call = &app.call;
    let expanded = app.expanded();
    let mic = call.mic.button(call.deafened);
    let mic_icon = if mic.off { Icon::MicOff } else { Icon::Mic };
    let (ears, ears_label) = ears(app);
    let look = |off: bool| if off { OFF } else { PLAIN };
    let (cam, screen) = (call.cam.live.is_some(), call.screen.live.is_some());
    let (cam_icon, cam_label) = if cam {
        (Icon::Camera, "Desligar câmera")
    } else {
        (Icon::CameraOff, "Ligar câmera")
    };
    let (screen_icon, screen_label) = if screen {
        (Icon::MonitorOff, "Parar de compartilhar a tela")
    } else {
        (Icon::Monitor, "Compartilhar a tela")
    };
    let (size_icon, size_label) = if expanded {
        (Icon::Minimize, "Sair do modo expandido")
    } else {
        (Icon::Maximize, "Modo expandido")
    };
    let go = |press: Press<'a, Message>, label, action: Action| {
        tip(press.on_press(Message::from(action)), label)
    };
    let in_use = call.crowded.then(|| app.cam_quality_in_use());
    let cam = split(
        ui,
        cam,
        (cam_icon, cam_label, Action::ToggleCam),
        Presets {
            menu: Menu::CamQuality,
            title: "Qualidade da câmera",
            preset: Quality::cam,
            value: app.prefs().cam_quality,
            in_use,
            pick: Action::SetCamQuality,
        },
    );
    let screen = split(
        ui,
        screen,
        (screen_icon, screen_label, Action::ToggleScreen),
        Presets {
            menu: Menu::ScreenQuality,
            title: "Qualidade da tela",
            preset: Quality::screen,
            value: app.prefs().screen_quality,
            in_use: None,
            pick: Action::SetScreenQuality,
        },
    );
    let leave = with_icon(Icon::Logout, 20.0, 8.0, Line::new("Sair", 14.0).font(BOLD));
    let leave = Press::new(leave, Face::new(JAMBO_DEEP, 12.0).text(WHITE))
        .height(52.0)
        .padding(sides(0.0, 20.0))
        .on_press(Message::from(Local::Leave));
    // Fora do modo expandido, quem abre a cesta é a fruta do logo.
    let jambos = (expanded && app.prefs().jambos).then(|| {
        let (back, _) = if app.basket_shown() { ON } else { PLAIN };
        let fruit = Press::new(Wiggle::new(26.0, ui.still()), Face::new(back, 12.0));
        go(
            fruit.width(52.0).height(52.0),
            "Cesta de jambos",
            Action::ToggleBasket,
        )
    });
    let all = row![
        go(
            control(mic_icon, look(mic.off), 12.0),
            mic.label,
            Action::ToggleMute
        ),
        go(
            control(ears, look(call.deafened), 12.0),
            ears_label,
            Action::ToggleDeafen
        ),
        cam,
        screen,
        go(
            control(size_icon, PLAIN, 12.0),
            size_label,
            Action::ToggleExpanded
        ),
    ]
    .push(jambos)
    .push(leave)
    .spacing(12)
    // Na janela mínima não cabem numa linha só.
    .wrap()
    .vertical_spacing(12)
    .align_x(iced::alignment::Horizontal::Center);
    let padding = if expanded {
        Padding::from([8.0, 16.0]).bottom(16)
    } else {
        Padding::from([16.0, 24.0]).bottom(28)
    };
    container(all)
        .center_x(Length::Fill)
        .padding(padding)
        .into()
}

struct Presets {
    menu: Menu,
    title: &'static str,
    preset: fn(Quality) -> VideoPreset,
    value: Quality,
    /// Quando o app baixou a qualidade sozinho (mais de 3 câmeras).
    in_use: Option<Quality>,
    pick: fn(Quality) -> Action,
}

/// Botão dividido: liga e desliga à esquerda, qualidade à direita.
fn split<'a>(
    ui: &Ui,
    on: bool,
    (shape, label, action): (Icon, &'a str, Action),
    presets: Presets,
) -> El<'a> {
    let look = if on { ON } else { PLAIN };
    let button = control(shape, look, corners(12.0, 0.0)).on_press(Message::from(action));
    let open = ui.menu.as_ref() == Some(&presets.menu);
    let arrow = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronUp
    };
    let (back, color) = match (on, open) {
        (true, _) => ON,
        (_, true) => (SELECTED, INK),
        _ => (RAISED, INK_SOFT),
    };
    let mut face = Face::new(back, corners(0.0, 12.0)).text(color);
    if !on {
        face = face.hover(SELECTED).hover_text(INK);
    }
    let caret = Press::new(icon(arrow, 16.0, None), face)
        .width(29.0)
        .height(52.0)
        .on_press(Message::from(Local::Menu(presets.menu.clone())));
    let title = presets.title;
    let menu = open.then(|| quality_menu(presets));
    let caret = Anchor::new(caret, menu, Place::Above, Local::CloseMenu.into());
    row![tip(button, label), space().width(1), tip(caret, title)].into()
}

fn quality_menu<'a>(presets: Presets) -> El<'a> {
    let title = container(caption(&presets.title.to_uppercase()));
    let mut all = column![title.padding(Padding::new(8.0).top(4))];
    for quality in Quality::ALL {
        let preset = (presets.preset)(quality);
        let on = quality == presets.value;
        let check = opt(on.then(|| icon(Icon::Check, 14.0, LEAF)));
        let words = column![
            Line::new(preset.label, 14.0).font(BOLD),
            theme::body(preset.hint, 12.0).color(MUTED)
        ];
        let line = row![container(check).width(16), words]
            .spacing(10)
            .align_y(Alignment::Center);
        let back = if on { RAISED } else { CLEAR };
        let item = Press::new(line, Face::new(back, 8.0).hover(RAISED).text(INK))
            .left()
            .width(Length::Fill)
            .padding(8)
            .on_press(chosen((presets.pick)(quality)));
        all = all.push(item);
    }
    if let Some(quality) = presets.in_use.filter(|q| *q != presets.value) {
        let name = (presets.preset)(quality).label.to_lowercase();
        let text = format!("Com mais de 3 câmeras no canal, a sua está em {name}.");
        all = all.push(container(theme::body(text, 12.0).color(AMBER)).padding(8));
    }
    container(all)
        .width(260)
        .padding(8)
        .style(floating(SIDE, LINE, 12.0))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widths(screens: &[bool], width: f32) -> Vec<Vec<f32>> {
        let rows = arrange(screens, width).into_iter();
        rows.map(|row| row.iter().map(|s| s.width).collect())
            .collect()
    }

    #[test]
    fn os_quadros_quebram_a_linha_e_crescem_ate_o_maximo() {
        // Centro da janela padrão: 1200 menos as colunas e as margens.
        let center = 1200.0 - 272.0 - 240.0 - 48.0;
        assert_eq!(widths(&[false], center), [[360.0]]);
        assert_eq!(widths(&[false, false], center), [[312.0, 312.0]]);
        let three = widths(&[false, false, false], center);
        assert_eq!(three, [vec![312.0, 312.0], vec![360.0]]);
        assert_eq!(widths(&[true, false], center), [[640.0], [360.0]]);
        assert_eq!(widths(&[], center), Vec::<Vec<f32>>::new());
    }

    #[test]
    fn quem_chega_no_maximo_deixa_a_sobra_pro_outro_e_a_linha_tem_uma_altura_so() {
        assert_eq!(widths(&[true, false], 960.0), [[584.0, 360.0]]);
        let row = &arrange(&[true, false], 960.0)[0];
        assert_eq!([row[0].height, row[1].height], [365.0, 365.0]);
        // Mais estreito que a base, encolhe em vez de sair da tela.
        assert_eq!(widths(&[true], 380.0), [[380.0]]);
    }
}
