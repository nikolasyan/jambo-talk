//! A tela de entrada (código do grupo, foto e nome), a de carregar, a de erro e o
//! diagnóstico de conexão.

use iced::{
    widget::{column, container, responsive, row, space, stack},
    Alignment, Element, Length, Size,
};
use jambo_app::{
    net::{self, Step, StepState},
    Action, App, View,
};

use super::{
    brand,
    export::export,
    parts::{self, *},
};
use crate::{
    art::{Icon, Picture},
    theme::{self, *},
    ui::{Local, Message, Start, Ui, CODE_FIELD, NAME_FIELD},
    widgets::{
        icon,
        loader::{loader, spinner},
        scene::{photo, sprite},
        Face, Line, Press,
    },
};

/// Centraliza o conteúdo em cima do fundo animado. Numa janela baixa, ele rola.
fn page<'a>(ui: &Ui, app: &App, margin: f32, width: f32, card: impl Fn() -> El<'a> + 'a) -> El<'a> {
    let content = responsive(move |size: Size| {
        let card = container(card()).max_width(width);
        let card = container(card)
            .center_x(Length::Fill)
            .padding(sides(margin, 24.0));
        scroll(middle(size.height, card))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    });
    stack![ground(ui, app), content].into()
}

fn splash<'a>(content: impl Into<El<'a>>) -> El<'a> {
    let all = column![brand::stacked(48.0), content.into()]
        .spacing(16)
        .align_x(Alignment::Center);
    container(all).center(Length::Fill).into()
}

pub fn loading<'a>(ui: &Ui, app: &App) -> El<'a> {
    splash(loader(
        64.0,
        "Conectando…",
        app.prefs().fancy_loader,
        ui.still(),
    ))
}

pub fn fatal(app: &App) -> El<'_> {
    let failure = app.failure();
    let title = failure.map_or("O Jambo Talk não está funcionando", |f| f.title);
    let center = |text: &'static str, color| {
        theme::body(text, 14.0)
            .color(color)
            .align_x(Alignment::Center)
    };
    let words = column![theme::bold(title, 18.0).align_x(Alignment::Center),]
        .push(failure.map(|f| center(f.why, MUTED)))
        .push(failure.map(|f| center(f.fix, INK)))
        .extend([
            center(
                "Se acontecer de novo, exporte o diagnóstico e mande pra quem cuida do app.",
                MUTED,
            )
            .into(),
            row![
                primary("Tentar de novo", 40.0, 22.0, 14.0)
                    .on_press(Message::from(Action::Restart)),
                ghost("Fechar", 40.0, 18.0, 14.0).on_press(Message::from(Action::Quit)),
            ]
            .spacing(10)
            .into(),
            export(app, true),
        ])
        .spacing(14)
        .max_width(460)
        .align_x(Alignment::Center);
    splash(words)
}

pub fn start<'a>(ui: &'a Ui, app: &'a App) -> El<'a> {
    let Some(form) = &ui.start else {
        return space().into();
    };
    page(ui, app, 48.0, 440.0, move || card(ui, app, form))
}

fn card<'a>(ui: &'a Ui, app: &'a App, form: &'a Start) -> El<'a> {
    let returning = app.profile.name.is_some() && app.profile.group_code.is_some();
    let switching = returning && Some(form.code.trim()) != app.profile.group_code.as_deref();
    let centered = |text: &'a str, size| {
        theme::body(text, size)
            .color(MUTED)
            .align_x(Alignment::Center)
    };
    let intro = column![
        theme::title("Como a galera vai te ver?", 26.0).align_x(Alignment::Center),
        centered(
            "Escolha uma foto, um nome e o código do grupo. Sem conta, sem senha.",
            15.0
        ),
    ]
    .spacing(8)
    .align_x(Alignment::Center);

    let size = Size::new(112.0, 112.0);
    let face: El<'a> = match ui.photo(form.person.avatar.as_deref()) {
        Some(image) => stack![
            photo(image, size).round(),
            sprite(Picture::Dashes, 112.0).tint(hex(0x5c3a40)),
        ]
        .into(),
        None => stack![
            sprite(Picture::Dashes, 112.0).tint(hex(0x5c3a40)),
            container(icon(Icon::ImagePlus, 32.0, MUTED)).center(112.0),
        ]
        .into(),
    };
    let picture =
        Press::new(face, Face::new(RAISED, PILL)).on_press(Message::from(Local::PickPhoto));
    let picture = column![
        tip(picture, "Escolher foto"),
        centered("Clique pra escolher uma imagem", 13.0)
    ]
    .spacing(10)
    .align_x(Alignment::Center);

    let name = field("Como te chamam no grupo", &form.person.name, |name| {
        Local::Name(name).into()
    })
    .id(NAME_FIELD);

    let error = ui.person_error(&form.person).or(app.form.error.as_deref());
    let button = if app.form.busy {
        "Entrando…"
    } else if returning && !switching {
        "Salvar"
    } else {
        "Entrar"
    };
    let can = form.ready() && !app.form.busy;
    let submit = primary(button, 48.0, 20.0, 15.0)
        .width(Length::Fill)
        .on_press(can.then(|| Local::Submit.into()));

    let mut all = column![
        brand::stacked(40.0),
        intro,
        picture,
        labeled("Seu nome", name)
    ]
    .spacing(22)
    .width(Length::Fill)
    .align_x(Alignment::Center);
    all = all.push(opt_line(error.map(|e| error_text(e, 13.0))));
    all = all.push(code(form, switching)).push(submit).push(centered(
        "Fica salvo só no seu computador. Da próxima vez, o app já abre direto nos canais.",
        12.0,
    ));
    let all = container(all)
        .padding(sides(40.0, 32.0))
        .style(surface(SIDE, Some(LINE_SOFT), 16.0));
    if !returning {
        return all.into();
    }
    let back = with_icon(
        Icon::ChevronLeft,
        18.0,
        8.0,
        Line::new("Voltar", 13.0).font(BOLD),
    );
    let back = Press::new(
        back,
        Face::bare(PILL).line(LINE).text(MUTED).hover_text(INK),
    )
    .height(34.0)
    .padding(iced::Padding::from([0.0, 14.0]).left(8))
    .on_press(Message::from(Action::Show(View::Channels)));
    stack![all, container(back).padding(16)].into()
}

/// Uma linha que, vazia, não abre um vão.
fn opt_line(content: Option<El<'_>>) -> Option<El<'_>> {
    content
}

fn code<'a>(form: &'a Start, switching: bool) -> El<'a> {
    let input = field(
        "Cole aqui o código que a galera te mandou",
        &form.code,
        |code| Local::Code(code).into(),
    )
    .id(CODE_FIELD)
    .size(14)
    // O código fica em letra de máquina de escrever; o texto de exemplo, não.
    .font(if form.code.is_empty() { BODY } else { CODE });
    let mut line = row![input].spacing(8);
    if form.created {
        let label = if form.copied { "Copiado!" } else { "Copiar" };
        let face = Face::new(RAISED, 8.0).line(LINE).text(INK);
        let copy = Press::new(Line::new(label, 14.0).font(BOLD), face)
            .height(44.0)
            .padding(sides(0.0, 14.0))
            .on_press(Message::from(Local::CopyCode));
        line = line.push(copy);
    }
    let mut all = column![line].spacing(8);
    if form.created {
        all = all.push(help("Código novo criado. Copie e mande pra galera pelo WhatsApp: quem tiver ele entra no grupo."));
    } else {
        let label = Line::new("Criar um grupo novo", 14.0).font(BOLD);
        let label = with_icon(Icon::Plus, 18.0, 8.0, label);
        let create = Press::new(label, Face::bare(PILL).line(LINE).text(INK))
            .width(Length::Fill)
            .height(42.0)
            .on_press(Message::from(Local::AskCode));
        all = all.push(create).push(help("Recebeu um código da galera? Cole no campo. Se é você quem está montando o grupo, crie um novo."));
    }
    if switching {
        let text = "Ao entrar, você sai do grupo atual: canais e membros dele somem deste PC. Pra voltar, é só usar o código dele de novo.";
        all = all.push(theme::body(text, 12.0).color(AMBER));
    }
    labeled("Código do grupo", all)
}

pub fn diagnostics<'a>(ui: &'a Ui, app: &'a App) -> El<'a> {
    page(ui, app, 40.0, 560.0, move || {
        let steps = app.diagnostics();
        let intro = column![
            theme::title(net::summary(&steps), 24.0),
            theme::body(
                "O app testa cada peça da chamada. Se algo falhar, ele diz o que fazer.",
                14.0
            )
            .color(MUTED),
        ]
        .spacing(6);
        let list = steps.into_iter().map(|s| step(s, ui.still()));
        let logs = column![
            theme::body(
                "Se não conectar, exporte o diagnóstico e mande o arquivo pra quem cuida do app.",
                13.0
            )
            .color(MUTED),
            export(app, false),
        ]
        .spacing(13);
        let again = Line::new("Testar de novo", 14.0).font(BOLD);
        let again = Press::new(
            with_icon(Icon::Refresh, 18.0, 8.0, again),
            Face::bare(PILL).line(LINE).text(INK),
        )
        .height(44.0)
        .padding(sides(0.0, 20.0))
        .on_press(Message::from(Action::TestAgain));
        let go = primary("Ir pros canais", 44.0, 20.0, 14.0)
            .on_press(Message::from(Action::Show(View::Channels)));
        let actions = container(row![again, go].spacing(12)).align_right(Length::Fill);
        let all = column![
            brand::plain(32.0),
            intro,
            column(list).spacing(4),
            logs,
            actions
        ]
        .spacing(22)
        .width(Length::Fill);
        container(all)
            .padding(32)
            .style(surface(SIDE, Some(LINE_SOFT), 16.0))
            .into()
    })
}

fn step<'a>(step: Step, still: bool) -> El<'a> {
    let (mark, back): (El<'a>, _) = match step.state {
        StepState::Ok => (icon(Icon::Check, 16.0, LEAF).into(), LEAF_BG),
        StepState::Failed => (icon(Icon::X, 16.0, PINK_SOFT).into(), MUTE_BG),
        StepState::Warned => (Line::new("!", 16.0).font(BOLD).color(AMBER).into(), RAISED),
        StepState::Waiting => (Line::new("…", 14.0).font(BOLD).color(AMBER).into(), RAISED),
        StepState::Pending => (spinner(14.0, 2.0, still), RAISED),
    };
    let mark = container(mark)
        .center(28.0)
        .style(surface(back, None, PILL));
    let mut words = column![
        theme::bold(step.title, 14.0),
        theme::body(step.detail, 13.0).color(MUTED)
    ]
    .spacing(2)
    .width(Length::Fill);
    if let Some(tip) = step.tip {
        let color = if step.state == StepState::Warned {
            AMBER
        } else {
            PINK_SOFT
        };
        words = words.push(theme::body(tip, 13.0).color(color));
    }
    if let Some(page) = step.page {
        let open =
            parts::link(page.label(), 14.0).on_press(Message::from(Action::OpenWindows(page)));
        words = words.push(container(open).padding(iced::Padding::ZERO.top(4)));
    }
    let back = if step.state == StepState::Failed {
        ALERT_BG
    } else {
        CLEAR
    };
    let all: Element<'a, Message> = row![mark, words].spacing(14).into();
    container(all)
        .padding(12)
        .style(surface(back, None, 10.0))
        .into()
}
