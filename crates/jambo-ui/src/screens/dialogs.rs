//! As janelinhas: nome (canal e grupo), perfil, conexões, a escolha do que compartilhar e o
//! menu de volume.

use iced::{
    gradient::Linear,
    widget::{column, container, row, space, stack},
    Alignment, Length, Padding, Radians, Size,
};
use jambo_app::{
    links::{describe_link, describe_numbers, LinkTone},
    Action, App, Picker, SoundOf, Source,
};
use jambo_core::MemberView;

use super::{
    call::volume_range,
    channels::{edit_profile, face, place_of},
    parts::*,
};
use crate::{
    art::Icon,
    theme::{self, *},
    ui::{Local, Message, NameForm, Naming, Person, Share, Ui, NAME_FIELD},
    widgets::{
        avatar,
        avatar::color_of,
        footed::Footed,
        icon,
        loader::spinner,
        scene::{photo, Still},
        shade::Shade,
        Avatar, Face, Line, Press,
    },
};

fn close() -> Message {
    Local::CloseDialog.into()
}

/// Digitar um nome: criar ou renomear canal, renomear o grupo.
pub fn name<'a>(app: &'a App, form: &'a NameForm) -> El<'a> {
    let (title, label, confirm) = match form.of {
        Naming::NewChannel => ("Criar canal de voz", "Nome do canal", "Criar"),
        Naming::Channel(_) => ("Editar canal", "Nome do canal", "Salvar"),
        Naming::Group => ("Renomear o grupo", "Nome do grupo", "Salvar"),
    };
    let busy = app.form.busy;
    let input = field("", &form.name, |name| Local::Name(name).into()).id(NAME_FIELD);
    let error = app.form.error.as_deref().map(|e| error_text(e, 13.0));

    let mut buttons = row![].spacing(10).align_y(Alignment::Center);
    // O Geral não pode ser apagado: sempre tem que haver um canal.
    if matches!(&form.of, Naming::Channel(id) if id != "geral") {
        let delete = if form.deleting {
            let label = Line::new("Apagar mesmo", 14.0).font(BOLD);
            Press::new(label, Face::new(MUTE_BG, PILL).text(PINK_SOFT))
                .on_press((!busy).then(|| Local::Delete.into()))
        } else {
            let label = Line::new("Apagar canal", 14.0).font(BOLD);
            Press::new(label, Face::bare(PILL).line(LINE).text(PINK_SOFT))
                .on_press(Message::from(Local::AskDelete))
        };
        buttons = buttons.push(delete.height(40.0).padding(sides(0.0, 16.0)));
    }
    let can = !form.name.trim().is_empty() && !busy;
    let buttons = buttons
        .push(space::horizontal())
        .push(ghost("Cancelar", 40.0, 16.0, 14.0).on_press(close()))
        .push(primary(confirm, 40.0, 16.0, 14.0).on_press(can.then(|| Local::Submit.into())));
    let all = column![labeled(label, input), help("Muda pra todo mundo do grupo."),]
        .spacing(8)
        .push(error);
    let all = column![all, buttons].spacing(14);
    Panel {
        title,
        subtitle: None,
        width: 420.0,
        height: None,
        compact: true,
        on_close: close(),
    }
    .show(container(all).padding(Padding::new(24.0).top(14)))
}

/// Lado da foto no perfil, e quanto dela fica por cima do banner.
const FACE: f32 = 96.0;
const OVER: f32 = 52.0;
/// Quanto de fundo separa a foto do banner.
const RING: f32 = 5.0;

/// O banner de alguém, três vezes mais largo que alto. Sem um, a cor da pessoa.
fn cover<'a>(ui: &Ui, id: &str, banner: Option<&str>, width: f32, curve: (f32, f32)) -> El<'a> {
    let size = Size::new(width, (width / 3.0).round());
    if let Some(image) = ui.photo(banner) {
        return photo(image, size).corners(curve.0, curve.1).into();
    }
    let color = color_of(id);
    let deep = iced::Color {
        r: color.r * 0.35,
        g: color.g * 0.35,
        b: color.b * 0.35,
        a: 1.0,
    };
    let radius = iced::border::top(curve.0).bottom(curve.1);
    container(space().width(size.width).height(size.height))
        .style(move |_| container::Style {
            background: Some(
                Linear::new(Radians(2.2))
                    .add_stop(0.0, color)
                    .add_stop(1.0, deep)
                    .into(),
            ),
            border: border(CLEAR, 0.0, radius),
            ..container::Style::default()
        })
        .into()
}

/// A foto por cima da borda de baixo do banner.
fn over_cover<'a>(cover: El<'a>, picture: impl Into<El<'a>>, width: f32, left: f32) -> El<'a> {
    let top = (width / 3.0).round() - OVER - RING;
    let picture = container(picture.into())
        .padding(RING)
        .style(surface(SIDE, None, PILL));
    let picture = container(picture).padding(Padding::ZERO.top(top).left(left - RING));
    // A primeira camada dá o tamanho às outras: sobra lugar pro resto da foto.
    let below = space().height(FACE + RING - OVER);
    stack![column![cover, below], picture].into()
}

/// O perfil de alguém: banner, foto, nome e onde está.
pub fn member<'a>(ui: &'a Ui, app: &'a App, m: &'a MemberView) -> El<'a> {
    const WIDTH: f32 = 460.0;
    const INSIDE: f32 = WIDTH - 2.0;
    let speaking = app.call.speaking.contains(&m.id);
    let picture: Avatar = face(ui, m, FACE).speaking(speaking).dim(!m.online);
    let top = cover(ui, &m.id, m.banner.as_deref(), INSIDE, (13.0, 0.0));
    let top = over_cover(top, picture, INSIDE, 24.0);
    let x = Press::new(
        icon(Icon::X, 20.0, None),
        Face::new(fade(BG, 0.6), PILL).hover(BG).text(WHITE),
    )
    .width(34.0)
    .height(34.0)
    .on_press(close());
    let x = container(x).align_right(Length::Fill).padding(12);

    let name = if m.is_me {
        format!("{} (você)", m.name)
    } else {
        m.name.clone()
    };
    let light = if m.online { LEAF } else { FAINT };
    let place = row![dot(10.0, light)]
        .push(m.screen.then(|| live(10.0, 5.0, 4.0)))
        .push(Line::new(place_of(app, m), 14.0).color(MUTED).fill())
        .spacing(8)
        .align_y(Alignment::Center);
    let words = column![Line::new(name, 24.0).font(TITLE).color(INK).fill(), place]
        .spacing(6)
        .width(Length::Fill);
    let edit = m.is_me.then(|| {
        let label = Line::new("Editar perfil", 14.0).font(BOLD);
        let label = with_icon(Icon::Pencil, 16.0, 8.0, label);
        Press::new(label, Face::bare(PILL).line(LINE).text(INK))
            .height(40.0)
            .padding(sides(0.0, 16.0))
            .on_press(edit_profile(app))
    });
    let words = row![words]
        .push(edit)
        .spacing(12)
        .align_y(Alignment::Center);
    let words = container(words).padding(Padding::new(24.0).top(12));
    let card = container(column![stack![top, x], words])
        .max_width(WIDTH)
        .width(Length::Fill)
        .padding(1)
        .style(surface(SIDE, Some(LINE), 14.0));
    Shade::new(card, close()).into()
}

/// Trocar o próprio nome, foto e banner.
pub fn profile<'a>(ui: &'a Ui, app: &'a App, person: &'a Person) -> El<'a> {
    let busy = app.form.busy;
    let name = if person.name.trim().is_empty() {
        "?"
    } else {
        &person.name
    };
    const WIDTH: f32 = 460.0;
    const INSIDE: f32 = WIDTH - 50.0;
    let id = &app.profile.id;
    // Aqui ela se mexe sempre: é pra ver como ficou.
    let picture = avatar(id, name, ui.photo(person.avatar.as_deref()), FACE)
        .moving(ui.moving(person.motion.as_ref()))
        .playing(true);
    let badge = container(icon(Icon::ImagePlus, 16.0, WHITE))
        .center(32.0)
        .style(|_| container::Style {
            background: Some(JAMBO.into()),
            border: border(SIDE, 3.0, PILL),
            ..container::Style::default()
        });
    let badge = container(badge).align_right(FACE).align_bottom(FACE);
    let picture = Press::new(stack![picture, badge], Face::bare(PILL))
        .on_press(Message::from(Local::PickPhoto));
    let label = Line::new("Trocar o banner", 13.0).font(BOLD);
    let label = container(with_icon(Icon::ImagePlus, 16.0, 8.0, label))
        .padding(sides(6.0, 12.0))
        .style(move |theme| container::Style {
            text_color: Some(WHITE),
            ..surface(fade(BG, 0.72), None, PILL)(theme)
        });
    let label = container(label)
        .align_right(INSIDE)
        .align_bottom((INSIDE / 3.0).round())
        .padding(10);
    let banner = cover(ui, id, person.banner.as_deref(), INSIDE, (10.0, 10.0));
    let banner = Press::new(stack![banner, label], Face::bare(10.0))
        .on_press(Message::from(Local::PickBanner));
    let pictures = over_cover(banner.into(), tip(picture, "Trocar a foto"), INSIDE, 16.0);
    let mut about = row![
        Line::new(
            if person.motion.is_some() {
                "Pros amigos, a foto só se mexe quando você fala"
            } else {
                "Clique na foto ou no banner pra trocar"
            },
            12.0
        )
        .color(MUTED),
        space::horizontal()
    ]
    .spacing(12);
    if person.avatar.is_some() {
        about = about.push(link("Tirar a foto", 12.0).on_press(Message::from(Local::DropPhoto)));
    }
    if person.banner.is_some() {
        about = about.push(link("Tirar o banner", 12.0).on_press(Message::from(Local::DropBanner)));
    }
    let input = field("", &person.name, |name| Local::Name(name).into()).id(NAME_FIELD);
    let error = ui.person_error(person).or(app.form.error.as_deref());
    let can = !person.name.trim().is_empty() && !busy;
    let label = if busy { "Salvando…" } else { "Salvar" };
    let buttons = row![
        ghost("Cancelar", 40.0, 18.0, 14.0).on_press(close()),
        primary(label, 40.0, 18.0, 14.0).on_press(can.then(|| Local::Submit.into())),
    ]
    .spacing(10);
    let all = column![pictures, about, labeled("Seu nome", input)]
        .push(error.map(|e| error_text(e, 13.0)))
        .push(container(buttons).align_right(Length::Fill))
        .spacing(14)
        .align_x(Alignment::Center);
    Panel {
        title: "Seu perfil",
        subtitle: None,
        width: WIDTH,
        height: None,
        compact: true,
        on_close: close(),
    }
    .show(container(all).padding(Padding::new(24.0).top(14)))
}

/// A sua conexão com cada pessoa do canal.
pub fn links<'a>(ui: &'a Ui, app: &'a App, numbers: bool) -> El<'a> {
    let channel = app.call.channel.as_deref().unwrap_or_default();
    let people = app.in_channel(channel);
    let people: Vec<_> = people.into_iter().filter(|m| !m.is_me).collect();
    let panel = Panel {
        title: "Suas conexões",
        subtitle: Some(
            "Você se liga direto com cada pessoa. Se só uma falha, o problema é entre vocês dois.",
        ),
        width: 520.0,
        height: None,
        compact: false,
        on_close: close(),
    };
    if people.is_empty() {
        let text = theme::body("Ninguém mais no canal por enquanto.", 13.0).color(MUTED);
        return panel.show(container(text).padding(Padding::from([14.0, 24.0]).bottom(24)));
    }
    let mut list = column![];
    for (i, m) in people.into_iter().enumerate() {
        if i > 0 {
            list = list.push(rule(LINE_SOFT));
        }
        list = list.push(link_row(ui, app, m, numbers));
    }
    let list = container(list).padding(Padding::from([8.0, 24.0]).bottom(16));

    let usage = ui.usage.map(|usage| {
        let cpu = usage.cpu.map_or("medindo o processador".to_owned(), |cpu| {
            format!("{}% do processador", cpu.to_string().replace('.', ","))
        });
        format!(
            "Jambo Talk neste PC: {cpu} · {} MB de memória",
            usage.memory_mb
        )
    });
    let label = if numbers {
        "Esconder números"
    } else {
        "Ver números"
    };
    let foot = row![
        theme::body(usage.unwrap_or_default(), 12.0)
            .color(MUTED)
            .width(Length::Fill),
        ghost(label, 34.0, 14.0, 13.0).on_press(Message::from(Local::ToggleNumbers)),
    ]
    .spacing(14)
    .align_y(Alignment::Center);
    let foot = container(foot).padding(Padding::from([12.0, 24.0]).bottom(18));
    let list = scroll(list).width(Length::Fill);
    panel.show(Footed::new(list, column![rule(LINE_SOFT), foot]))
}

fn link_row<'a>(ui: &'a Ui, app: &'a App, m: &'a MemberView, numbers: bool) -> El<'a> {
    let status = app.link_sample(&m.id).map(|s| describe_link(&s));
    let link = app.call.links.get(&m.id).filter(|_| numbers);
    let rows = link.map(|l| describe_numbers(&l.numbers));
    let rows = rows.unwrap_or_default();
    let (color, title) = match &status {
        Some(status) => (
            match status.tone {
                LinkTone::Good => LEAF,
                LinkTone::Warn => AMBER,
                LinkTone::Bad => PINK_SOFT,
            },
            status.title.clone(),
        ),
        None => (AMBER, "Medindo…".into()),
    };
    let title = row![dot(8.0, color), theme::semi(title, 13.0).color(color)]
        .spacing(8)
        .align_y(Alignment::Center);
    let mut words = column![Line::new(m.name.as_str(), 14.0).font(BOLD).fill(), title]
        .spacing(2)
        .width(Length::Fill);
    let retry = status.as_ref().is_some_and(|s| s.can_retry);
    if let Some(status) = status {
        words = words.push(theme::body(status.detail, 12.0).color(MUTED));
    }
    let detailed = !rows.is_empty();
    if detailed {
        let rows = rows.into_iter().map(|(name, text)| {
            row![
                container(Line::new(name, 12.0).color(MUTED)).width(96),
                theme::body(text, 12.0).width(Length::Fill)
            ]
            .spacing(12)
            .into()
        });
        words = words.push(container(column(rows).spacing(4)).padding(Padding::ZERO.top(6)));
    }
    let mut line = row![
        face(ui, m, 40.0).speaking(app.call.speaking.contains(&m.id)),
        words
    ]
    .spacing(14)
    .align_y(if detailed {
        Alignment::Start
    } else {
        Alignment::Center
    });
    if retry {
        let waiting = ui.retrying(&m.id);
        let label = if waiting {
            "Tentando…"
        } else {
            "Tentar de novo"
        };
        let id = m.id.clone();
        let button = ghost(label, 34.0, 14.0, 13.0);
        line = line.push(button.on_press((!waiting).then(|| Local::Retry(id).into())));
    }
    container(line).padding(sides(12.0, 0.0)).into()
}

/// O que compartilhar: uma das telas ou uma janela. Na v0.1.3 quem mostrava era o navegador.
pub fn picker<'a>(ui: &'a Ui, picker: &'a Picker, share: Share) -> El<'a> {
    let cancel = || Message::from(Action::CancelPicker);
    let panel = Panel {
        title: "Compartilhar a tela",
        subtitle: Some("Escolha uma tela inteira ou só uma janela."),
        width: 640.0,
        height: Some(600.0),
        compact: false,
        on_close: cancel(),
    };
    let list: El<'a> = match &picker.sources {
        None => container(
            row![
                spinner(18.0, 2.0, ui.still()),
                theme::body("Procurando as telas e janelas…", 14.0).color(MUTED)
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .center(Length::Fill)
        .into(),
        Some(all) if all.is_empty() => {
            container(theme::body("Não achei nenhuma tela nem janela pra mostrar. Abra a janela que você quer mostrar e tente de novo.", 14.0).color(MUTED).align_x(Alignment::Center))
                .center(Length::Fill)
                .padding(24)
                .into()
        }
        Some(all) => {
            let group = |label, windows| -> Option<El<'a>> {
                let of_kind = all.iter().filter(|s| s.is_window == windows);
                let items: Vec<El<'a>> = of_kind.map(|s| source(ui, s, share.source)).collect();
                if items.is_empty() {
                    return None;
                }
                let mut rows = column![caption(label)].spacing(10);
                let mut items = items.into_iter().peekable();
                while items.peek().is_some() {
                    let mut line: Vec<El<'a>> = items.by_ref().take(3).collect();
                    line.resize_with(3, || space::horizontal().into());
                    rows = rows.push(row(line).spacing(10));
                }
                Some(rows.into())
            };
            let all = column![]
                .push(group("TELAS", false))
                .push(group("JANELAS", true))
                .spacing(20);
            scroll(container(all).padding(sides(16.0, 24.0)))
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        }
    };
    let words = column![
        Line::new("Mandar o som junto", 13.0).font(SEMI),
        help("A voz da galera não vai no som.")
    ]
    .width(Length::Fill);
    let sound = row![tick(share.sound), words].spacing(12);
    let sound = Press::new(sound, Face::bare(8.0).text(INK))
        .left()
        .width(Length::Fill)
        .on_press(Message::from(Local::ShareSound(!share.sound)));
    // Uma janela que fechou enquanto isso não conta.
    let sources = picker.sources.as_deref().unwrap_or_default();
    let ready = share
        .source
        .filter(|id| sources.iter().any(|s| s.id == *id));
    let foot = row![
        sound,
        ghost("Cancelar", 40.0, 18.0, 14.0).on_press(cancel()),
        primary("Compartilhar", 40.0, 22.0, 14.0)
            .on_press(ready.map(|id| Message::from(Local::Share(id)))),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let foot = container(foot).padding(sides(12.0, 24.0));
    panel.show(column![list, rule(LINE_SOFT), foot])
}

fn source<'a>(ui: &Ui, source: &'a Source, picked: Option<u64>) -> El<'a> {
    let on = picked == Some(source.id);
    let shape = if source.is_window {
        Icon::Window
    } else {
        Icon::Monitor
    };
    let place = Size::new(168.0, 94.5);
    let image: Still = match ui.thumb(source.id) {
        Some(thumb) => photo(thumb, place),
        None => icon(shape, 32.0, FAINT),
    };
    let image = container(image)
        .center_x(Length::Fill)
        .center_y(94.5)
        .style(surface(BG, None, 6.0));
    let name = Line::new(source.name.as_str(), 13.0).font(SEMI).fill();
    let line = if on { JAMBO } else { LINE };
    let back = if on { SELECTED } else { RAISED };
    let content = column![image, name].spacing(8);
    Press::new(
        content,
        Face::new(back, 10.0).line(line).hover(SELECTED).text(INK),
    )
    .border(if on { 2.0 } else { 1.0 })
    .width(Length::Fill)
    .padding(8)
    .on_press(Message::from(Local::Pick(source.id)))
    .on_double(Local::Share(source.id).into())
    .into()
}

/// O quadradinho de ligado ou desligado.
pub fn tick<'a>(on: bool) -> El<'a> {
    let (back, line) = if on { (JAMBO, JAMBO) } else { (BG, FAINT) };
    let mark = opt(on.then(|| icon(Icon::Check, 13.0, WHITE)));
    let mark = container(mark)
        .center(18.0)
        .style(surface(back, Some(line), 4.0));
    container(mark).padding(Padding::ZERO.top(2)).into()
}

/// A bolinha de uma escolha entre várias.
pub fn radio<'a>(on: bool) -> El<'a> {
    let line = if on { JAMBO } else { FAINT };
    let mark = opt(on.then(|| dot(10.0, JAMBO)));
    let mark = container(mark)
        .center(18.0)
        .style(surface(BG, Some(line), PILL));
    container(mark).padding(Padding::ZERO.top(2)).into()
}

/// O volume de uma pessoa ou do som da tela dela, só pra você.
pub fn volume<'a>(app: &App, id: &'a str, name: &str, of: SoundOf) -> El<'a> {
    let (title, volume) = match of {
        SoundOf::Voice => (format!("Volume de {name}"), app.saved().volume_of(id)),
        SoundOf::Screen => (
            format!("Som da tela de {name}"),
            app.saved().live_volume_of(id),
        ),
    };
    let percent = (volume * 100.0).round();
    let color = if percent > 100.0 { AMBER } else { INK };
    let number = Line::new(format!("{percent}%"), 14.0).color(color);
    let slider = row![
        icon(Icon::Volume, 18.0, MUTED),
        volume_range(id, of, percent),
        container(number).align_right(44),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let button = |label: &str| {
        let face = Face::bare(8.0).line(LINE).text(INK).off(0.5);
        Press::new(Line::new(label, 12.0).font(SEMI), face)
            .width(Length::Fill)
            .height(32.0)
    };
    // A tela volta ao volume de antes de silenciar. A voz, só pelo controle.
    let hush = match of {
        SoundOf::Screen => Message::from(Action::ToggleScreenMute(id.to_owned())),
        SoundOf::Voice => Message::from(Local::Silence(id.to_owned())),
    };
    let label = match of {
        SoundOf::Screen if volume <= 0.0 => "Ligar o som",
        _ => "Silenciar",
    };
    let set = Action::SetVolume {
        id: id.to_owned(),
        of,
        volume: 1.0,
    };
    let back = (percent - 100.0).abs() > 0.5;
    let buttons = row![
        button(label).on_press(hush),
        button("Voltar pra 100%").on_press(back.then(|| set.into())),
    ]
    .spacing(8);
    let clean = (of == SoundOf::Voice).then(|| {
        let on = app.saved().cleaned.contains(id);
        let words = column![
            Line::new("Tirar o ruído desta pessoa", 13.0).font(SEMI),
            theme::body("Limpa a voz dela aqui, como ventilador e teclado.", 11.0).color(MUTED)
        ]
        .spacing(2)
        .width(Length::Fill);
        Press::new(row![tick(on), words].spacing(10), Face::bare(6.0))
            .left()
            .width(Length::Fill)
            .on_press(Message::from(Action::ToggleClean(id.to_owned())))
    });
    let all = column![Line::new(title, 14.0).font(BOLD).fill(), slider, buttons]
        .push(clean)
        .push(Line::new("Só muda pra você.", 12.0).color(FAINT))
        .spacing(10);
    container(all)
        .width(260)
        .padding(12)
        .style(floating(SIDE, LINE, 12.0))
        .into()
}
