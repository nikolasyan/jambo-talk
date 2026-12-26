//! A tela principal: canais à esquerda, o canal no centro, membros à direita. No modo
//! expandido as duas colunas somem.

use iced::{
    widget::{column, container, hover, row, space, stack},
    Alignment, Length, Padding,
};
use jambo_app::{links::LinkTone, texts, Action, App, SoundOf, View};
use jambo_core::{ChannelView, MemberView, NetStatus};

use super::{brand, call, parts::*};
use crate::{
    art::Icon,
    theme::{self, *},
    ui::{Dialog, Local, Message, NameForm, Naming, Person, Ui},
    widgets::{avatar, basket::Basket, icon, Avatar, Face, Line, Press},
};

pub fn channels<'a>(ui: &'a Ui, app: &'a App) -> El<'a> {
    let expanded = app.expanded();
    let selected = app.selected();
    let here = app.call.channel.as_deref() == Some(selected);
    let center = if here {
        call::call(ui, app)
    } else {
        preview(ui, app)
    };
    let center = column![
        opt((!expanded).then(|| header(app, selected, here))),
        center
    ]
    .width(Length::Fill)
    .height(Length::Fill);
    row![
        opt((!expanded).then(|| sidebar(ui, app, selected))),
        center,
        opt((!expanded).then(|| members(ui, app)))
    ]
    .into()
}

fn header<'a>(app: &'a App, selected: &'a str, here: bool) -> El<'a> {
    let count = app.in_channel(selected).len();
    let words = if count > 0 {
        format!("{} no canal", texts::people(count))
    } else {
        "Canal vazio".into()
    };
    let name = Line::new(app.channel_name(selected), 18.0)
        .font(TITLE)
        .color(INK)
        .fill();
    let links = (here && count > 1).then(|| {
        let tone = match app.links_tone() {
            LinkTone::Good => LEAF,
            LinkTone::Warn => AMBER,
            LinkTone::Bad => PINK,
        };
        let label = row![
            icon(Icon::Signal, 16.0, tone),
            Line::new("Conexões", 13.0).font(BOLD)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let button = Press::new(label, Face::bare(PILL).line(LINE).text(INK_SOFT))
            .height(32.0)
            .padding(sides(0.0, 14.0))
            .on_press(Message::from(Local::Open(Dialog::Links { numbers: false })));
        tip(button, "Ver a sua conexão com cada pessoa")
    });
    let line = row![icon(Icon::Volume, 20.0, MUTED), name]
        .push(links)
        .push(Line::new(words, 13.0).color(MUTED))
        .spacing(10)
        .align_y(Alignment::Center);
    let line = container(line)
        .height(HEADER - 1.0)
        .padding(sides(0.0, 24.0))
        .align_y(Alignment::Center);
    column![line, rule(LINE_SOFT)].into()
}

/// A foto de alguém.
pub fn face(ui: &Ui, member: &MemberView, size: f32) -> Avatar {
    let photo = ui.photo(member.avatar.as_deref());
    let moving = ui.moving(member.motion.as_ref());
    avatar(&member.id, &member.name, photo, size).moving(moving)
}

/// Abre o perfil de alguém.
fn see(member: &MemberView) -> Message {
    Local::Open(Dialog::Member(member.id.clone())).into()
}

/// Abre o seu perfil pra mudar.
pub fn edit_profile(app: &App) -> Message {
    let profile = &app.profile;
    Local::Open(Dialog::Profile(Person {
        name: profile.name.clone().unwrap_or_default(),
        avatar: profile.avatar.clone(),
        banner: profile.banner.clone(),
        motion: profile.motion.clone(),
        error: None,
    }))
    .into()
}

/// Onde a pessoa está.
pub fn place_of(app: &App, member: &MemberView) -> String {
    match &member.channel {
        _ if !member.online => "Offline".into(),
        Some(channel) => format!("em {}", app.channel_name(channel)),
        None => "Online".into(),
    }
}

/// O botão direito ou a tecla de menu em alguém abre o volume dele, menos em você.
pub fn volume_of<'a>(
    press: Press<'a, Message>,
    member: &'a MemberView,
    of: SoundOf,
) -> Press<'a, Message> {
    if member.is_me {
        return press;
    }
    press.on_right(move |at| {
        let (id, name) = (member.id.clone(), member.name.clone());
        Local::VolumeOf { id, name, of, at }.into()
    })
}

fn sidebar<'a>(ui: &'a Ui, app: &'a App, selected: &'a str) -> El<'a> {
    let list = app
        .group
        .channels
        .iter()
        .map(|c| channel(ui, app, c, selected));
    let add = icon_button(Icon::Plus, 16.0, 24.0, FAINT)
        .on_press(open_name(Naming::NewChannel, String::new()));
    let label = row![
        container(caption("CANAIS DE VOZ")).padding(Padding::ZERO.left(8)),
        space::horizontal(),
        tip(add, "Criar canal"),
        space().width(4),
    ]
    .align_y(Alignment::Center)
    .height(24.0);
    let list = column![label, column(list).spacing(4)].spacing(12);
    let list = scroll(container(list).padding(sides(16.0, 12.0)))
        .width(Length::Fill)
        .height(Length::Fill);

    let connected = app.call.channel.as_deref().map(|id| {
        let place = format!("{} · {}", app.channel_name(id), app.group.name);
        let words = column![
            Line::new("Voz conectada", 13.0)
                .font(BOLD)
                .color(LEAF)
                .fill(),
            Line::new(place, 12.0).color(MUTED).fill(),
        ];
        let line = row![dot(8.0, LEAF), words]
            .spacing(10)
            .align_y(Alignment::Center);
        column![rule(LINE), container(line).padding(sides(10.0, 16.0))]
    });
    let all = column![
        group(ui, app),
        rule(LINE),
        list,
        opt(connected),
        rule(LINE),
        me(ui, app)
    ];
    let all = container(all)
        .width(SIDEBAR - 1.0)
        .height(Length::Fill)
        .style(surface(SIDE, None, 0.0));
    row![all, vertical_rule(LINE)].into()
}

fn open_name(of: Naming, name: String) -> Message {
    Local::Open(Dialog::Name(NameForm {
        of,
        name,
        deleting: false,
    }))
    .into()
}

fn group<'a>(ui: &'a Ui, app: &'a App) -> El<'a> {
    // O botão da fruta é maior que ela, e o logo não pode sair do lugar por isso.
    let (brand, room) = if app.prefs().jambos && app.call.channel.is_some() {
        let toggle = Action::ToggleBasket.into();
        (brand::with_button(24.0, toggle, ui.still()), brand::ROOM)
    } else {
        (brand::plain(24.0), 0.0)
    };
    let brand = container(brand).padding(
        Padding::ZERO
            .top(20.0 - room)
            .left(20.0 - room)
            .bottom(14.0 - room),
    );
    let name = Line::new(app.group.name.as_str(), 20.0)
        .font(TITLE)
        .line_height(1.2)
        .fill();
    let rename = || open_name(Naming::Group, app.group.name.clone());
    let name = Press::new(name, Face::bare(4.0).text(INK))
        .left()
        .width(Length::Fill)
        .on_press(rename());
    let pencil = container(icon(Icon::Pencil, 15.0, FAINT))
        .align_right(Length::Fill)
        .align_y(Alignment::Center)
        .height(Length::Fill);
    let name = tip(
        hover(container(name).padding(Padding::ZERO.right(22)), pencil),
        "Renomear o grupo",
    );

    let color = match app.net.status {
        NetStatus::Starting => FAINT,
        NetStatus::Searching => AMBER,
        NetStatus::Connected => LEAF,
        NetStatus::Offline => PINK,
    };
    let status = format!(
        "{} · {} de {} online",
        app.net.status_text(),
        app.online().count(),
        app.members.len()
    );
    let status = row![dot(8.0, color), Line::new(status, 12.0).fill()]
        .spacing(8)
        .align_y(Alignment::Center);
    let status = Press::new(status, Face::bare(4.0).text(MUTED).hover_text(INK_SOFT))
        .left()
        .width(Length::Fill)
        .padding(sides(2.0, 0.0))
        .on_press(Message::from(Action::Show(View::Diagnostics)));
    let status = tip(status, "Abrir o diagnóstico de conexão");
    let below =
        container(column![name, status].spacing(6)).padding(Padding::from([0.0, 20.0]).bottom(16));
    column![brand, below].into()
}

fn channel<'a>(ui: &'a Ui, app: &'a App, channel: &'a ChannelView, selected: &str) -> El<'a> {
    let inside = app.in_channel(&channel.id);
    let active = channel.id == selected;
    let count =
        (!inside.is_empty()).then(|| Line::new(inside.len().to_string(), 12.0).color(MUTED));
    let name = Line::new(channel.name.as_str(), 14.0).font(SEMI).fill();
    let line = row![icon(Icon::Volume, 18.0, None), name]
        .push(count)
        .spacing(10)
        .align_y(Alignment::Center);
    let (back, over, text) = if active {
        (SELECTED, SELECTED, INK)
    } else {
        (CLEAR, RAISED, INK_SOFT)
    };
    let id = &channel.id;
    let button = Press::new(line, Face::new(back, 8.0).hover(over).text(text))
        .left()
        .width(Length::Fill)
        .height(44.0)
        .padding(sides(0.0, 10.0))
        .on_press(Message::from(Action::Select(id.clone())))
        .on_double(Action::Join(id.clone()).into());
    let edit = Press::new(
        icon(Icon::Pencil, 14.0, None),
        Face::new(RAISED, 6.0).text(FAINT).hover_text(INK),
    )
    .width(26.0)
    .height(26.0)
    .on_press(open_name(Naming::Channel(id.clone()), channel.name.clone()));
    let edit = container(tip(edit, "Renomear ou apagar"))
        .padding(Padding::ZERO.right(6))
        .align_right(Length::Fill)
        .align_y(Alignment::Center)
        .height(44.0);
    let people = inside.into_iter().map(|m| inside_row(ui, app, m));
    let people = column(people).spacing(2);
    let people = container(people).padding(Padding::ZERO.top(4).bottom(8).left(38));
    let people = (!app.in_channel(id).is_empty()).then_some(people);
    column![hover(button, edit), opt(people)].into()
}

fn inside_row<'a>(ui: &'a Ui, app: &'a App, m: &'a MemberView) -> El<'a> {
    let speaking = app.call.speaking.contains(&m.id);
    let color = if m.is_me { INK } else { INK_SOFT };
    let mut flags = row![].spacing(6).align_y(Alignment::Center);
    if m.screen {
        flags = flags.push(live(10.0, 6.0, 4.0));
    }
    if m.cam {
        flags = flags.push(tip(icon(Icon::Camera, 15.0, MUTED), "Câmera ligada"));
    }
    if !m.mic {
        flags = flags.push(tip(
            icon(Icon::MicOff, 15.0, PINK_SOFT),
            "Microfone desligado",
        ));
    }
    let line = row![
        face(ui, m, 24.0).speaking(speaking),
        Line::new(m.name.as_str(), 14.0).color(color).fill(),
        flags,
        space().width(2),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let line = Press::new(line, Face::bare(6.0).hover(RAISED))
        .left()
        .width(Length::Fill)
        .height(32.0)
        .on_press(see(m));
    volume_of(line, m, SoundOf::Voice).into()
}

/// O botão de microfone, áudio ou ajustes do seu painel.
fn toggle<'a>(shape: Icon, off: bool, label: &'a str, action: Action) -> El<'a> {
    let color = if off { PINK_SOFT } else { INK_SOFT };
    let face = Face::bare(8.0).text(color).hover(RAISED);
    let button = Press::new(icon(shape, 20.0, None), face)
        .width(44.0)
        .height(44.0)
        .on_press(Message::from(action));
    tip(button, label)
}

fn me<'a>(ui: &'a Ui, app: &'a App) -> El<'a> {
    let profile = &app.profile;
    let name = profile.name.as_deref().unwrap_or_default();
    let photo = ui.photo(profile.avatar.as_deref());
    let picture = avatar(&profile.id, name, photo, 36.0)
        .moving(ui.moving(profile.motion.as_ref()))
        .playing(app.call.speaking.contains(&profile.id))
        .online(true)
        .ground(SIDE_DEEP);
    let words = column![
        Line::new(name, 14.0).font(BOLD).fill(),
        Line::new(app.my_status(), 12.0).color(MUTED).fill(),
    ];
    let line = row![picture, words].spacing(10).align_y(Alignment::Center);
    let profile = Press::new(line, Face::bare(8.0).text(INK).hover(RAISED))
        .left()
        .width(Length::Fill)
        .padding(6)
        .on_press(edit_profile(app));
    let mic = app.call.mic.button(app.call.deafened);
    let shape = if mic.off { Icon::MicOff } else { Icon::Mic };
    let (ears, label) = ears(app);
    let line = row![
        tip(profile, "Trocar nome, foto e banner"),
        toggle(shape, mic.off, mic.label, Action::ToggleMute),
        toggle(ears, app.call.deafened, label, Action::ToggleDeafen),
        toggle(Icon::Settings, false, "Ajustes", Action::OpenSettings),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    container(line)
        .width(Length::Fill)
        .padding(Padding::from([10.0, 8.0]).left(6))
        .style(surface(SIDE_DEEP, None, 0.0))
        .into()
}

/// O ícone e o nome do botão de áudio.
pub fn ears(app: &App) -> (Icon, &'static str) {
    if app.call.deafened {
        (Icon::HeadphonesOff, "Ligar áudio")
    } else {
        (Icon::Headphones, "Desligar áudio")
    }
}

/// Antes de entrar no canal: quem está lá e o botão de entrar.
fn preview<'a>(ui: &'a Ui, app: &'a App) -> El<'a> {
    let channel = app.selected();
    let inside = app.in_channel(channel);
    let names: Vec<&str> = inside.iter().map(|m| m.name.as_str()).collect();
    let title = texts::preview_title(&names, app.channel_name(channel));
    let text = if inside.is_empty() {
        "Entre e fique esperando: quem abrir o app vai ver você aqui."
    } else {
        "Entre no canal pra falar com eles. As câmeras e as telas compartilhadas só aparecem depois que você entra."
    };
    let joining = app.call.joining.is_some();
    let label = if joining {
        "Entrando…"
    } else if app.call.channel.is_some() {
        "Trocar pra este canal"
    } else {
        "Entrar no canal"
    };
    let label = with_icon(Icon::Volume, 18.0, 10.0, Line::new(label, 15.0).font(BOLD));
    let button = Press::new(label, Face::new(JAMBO, PILL).text(WHITE).off(0.6))
        .height(48.0)
        .padding(sides(0.0, 28.0))
        .on_press((!joining).then(|| Message::from(Action::Join(channel.to_owned()))));

    let faces = inside.iter().take(6).map(|m| {
        let picture = Press::new(face(ui, m, 96.0).ground(BG), Face::bare(PILL)).on_press(see(m));
        column![
            picture,
            container(Line::new(m.name.as_str(), 14.0).font(SEMI)).max_width(120)
        ]
        .spacing(12)
        .align_x(Alignment::Center)
        .into()
    });
    let faces = (!inside.is_empty()).then(|| {
        // Três por linha, no meio.
        let mut rows = column![].spacing(28).align_x(Alignment::Center);
        let mut faces: Vec<El<'a>> = faces.collect();
        while !faces.is_empty() {
            let rest = faces.split_off(faces.len().min(4));
            rows = rows.push(row(std::mem::replace(&mut faces, rest)).spacing(28));
        }
        container(rows).padding(Padding::ZERO.bottom(8))
    });
    let error = app.call.error.as_deref().map(|e| error_text(e, 15.0));
    let all = column![]
        .push(faces)
        .push(theme::title(title, 30.0).align_x(Alignment::Center))
        .push(
            container(
                theme::body(text, 15.0)
                    .color(MUTED)
                    .align_x(Alignment::Center),
            )
            .max_width(440),
        )
        .push(error)
        .push(button)
        .spacing(20)
        .max_width(520)
        .align_x(Alignment::Center);
    let all = container(all).center(Length::Fill).padding(24);
    stack![ground(ui, app), all].into()
}

/// A coluna da direita. Recolhida, vira uma faixa fina que abre de novo.
fn members<'a>(ui: &'a Ui, app: &'a App) -> El<'a> {
    let online = app.online().count();
    if !app.saved().members_open {
        let inside = column![
            icon(Icon::Users, 20.0, None),
            Line::new(online.to_string(), 12.0).font(BOLD)
        ]
        .spacing(6)
        .align_x(Alignment::Center);
        let inside = container(inside)
            .height(Length::Fill)
            .padding(Padding::ZERO.top(20));
        let face = Face::new(SIDE, 0.0)
            .hover(RAISED)
            .text(MUTED)
            .hover_text(INK);
        let rail = Press::new(inside, face)
            .width(RAIL - 1.0)
            .height(Length::Fill)
            .on_press(Message::from(Action::ToggleMembers));
        let rail = tooltip_left(rail, "Mostrar membros");
        return row![vertical_rule(LINE), rail].into();
    }
    let hide = icon_button(Icon::ChevronsRight, 18.0, 30.0, FAINT)
        .on_press(Message::from(Action::ToggleMembers));
    let label = |text: String| {
        let caption = caption(&text);
        container(caption).padding(Padding::ZERO.left(8))
    };
    let head = row![
        label(format!("ONLINE — {online}")),
        space::horizontal(),
        tip(hide, "Esconder membros")
    ]
    .align_y(Alignment::Center);
    let mut list = column![head, space().height(8)];
    for m in app.online() {
        list = list.push(member(ui, app, m));
    }
    let offline = app.offline().count();
    if offline > 0 {
        list = list.push(
            label(format!("OFFLINE — {offline}")).padding(Padding::new(8.0).top(20).right(0)),
        );
    }
    for m in app.offline() {
        let name = Line::new(m.name.as_str(), 14.0)
            .font(SEMI)
            .color(MUTED)
            .fill();
        let line = row![face(ui, m, 32.0).dim(true), name]
            .spacing(12)
            .align_y(Alignment::Center);
        let line = Press::new(line, Face::bare(8.0).hover(RAISED))
            .left()
            .width(Length::Fill)
            .padding(sides(6.0, 8.0))
            .on_press(see(m));
        list = list.push(line);
    }
    let list = scroll(container(list).padding(sides(14.0, 16.0)))
        .width(Length::Fill)
        .height(Length::Fill);
    let basket = app.basket_shown().then(|| {
        container(basket(ui))
            .center_x(Length::Fill)
            .padding(Padding::from([16.0, 0.0]))
    });
    let all = container(column![list, opt(basket)])
        .width(MEMBERS - 1.0)
        .height(Length::Fill)
        .style(surface(SIDE, None, 0.0));
    row![vertical_rule(LINE), all].into()
}

/// A cesta de jambos, pra pegar um e arremessar.
pub fn basket(ui: &Ui) -> Basket<'_, Message> {
    let (holding, still) = (ui.jambos.holding(), ui.still());
    Basket::new(|hand| Local::Hand(hand).into(), holding, still)
}

fn tooltip_left<'a>(content: impl Into<El<'a>>, text: &'a str) -> El<'a> {
    // Embaixo ou em cima de uma coluna inteira, a explicação cairia fora da janela.
    let bubble = container(theme::body(text, 12.0).color(INK_SOFT))
        .padding(sides(5.0, 10.0))
        .style(floating(SIDE_DEEP, LINE, 8.0));
    iced::widget::tooltip(content, bubble, iced::widget::tooltip::Position::Left)
        .gap(6)
        .delay(std::time::Duration::from_millis(500))
        .into()
}

fn member<'a>(ui: &'a Ui, app: &'a App, m: &'a MemberView) -> El<'a> {
    let name = if m.is_me {
        format!("{} (você)", m.name)
    } else {
        m.name.clone()
    };
    let place = row![]
        .push(m.screen.then(|| live(10.0, 5.0, 4.0)))
        .push(Line::new(place_of(app, m), 12.0).color(MUTED).fill())
        .spacing(4)
        .align_y(Alignment::Center);
    let picture = face(ui, m, 32.0)
        .online(true)
        .speaking(app.call.speaking.contains(&m.id));
    let words = column![Line::new(name, 14.0).font(SEMI).color(INK).fill(), place];
    let line = row![picture, words].spacing(12).align_y(Alignment::Center);
    let line = Press::new(line, Face::bare(8.0).hover(RAISED))
        .left()
        .width(Length::Fill)
        .padding(sides(6.0, 8.0))
        .on_press(see(m));
    volume_of(line, m, SoundOf::Voice).into()
}
