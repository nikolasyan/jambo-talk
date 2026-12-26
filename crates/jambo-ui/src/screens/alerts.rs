//! Os avisos: a faixa de atualização, os problemas (o que houve, por quê e o que fazer) e o
//! estado da conexão com o grupo.

use iced::{
    widget::{column, container, opaque, row},
    Alignment, Length, Padding,
};
use jambo_app::{Action, App, Screen};

use super::{
    export::export,
    parts::{icon_button, sides, El},
};
use crate::{
    art::Icon,
    theme::{self, *},
    ui::Message,
    widgets::{icon, Face, Line, Press},
};

/// Faixa no topo quando uma versão nova já foi baixada.
pub fn banner(app: &App) -> Option<El<'_>> {
    let text = app.updates.banner(app.call.channel.is_some())?;
    let installing = app.updates.installing;
    let label = if installing {
        "Instalando…"
    } else {
        "Reiniciar agora"
    };
    let button = Press::new(
        Line::new(label, 13.0).font(BOLD),
        Face::new(WHITE, PILL).text(JAMBO_DEEP),
    )
    .height(30.0)
    .padding(sides(0.0, 14.0))
    .on_press((!installing).then(|| Message::from(Action::InstallUpdate)));
    let error = app.updates.error.as_deref();
    let error = error.map(|e| theme::body(e, 13.0).color(BANNER_ERROR));
    // Um embaixo do outro: lado a lado, na janela pequena, o erro espremia o texto.
    let words = column![theme::body(text, 13.0).color(WHITE)]
        .push(error)
        .spacing(2)
        .width(Length::Fill);
    let line = row![icon(Icon::Download, 18.0, WHITE), words, button]
        .spacing(12)
        .align_y(Alignment::Center);
    let banner = container(line)
        .width(Length::Fill)
        .padding(sides(8.0, 16.0))
        .style(surface(JAMBO_DEEP, None, 0.0));
    Some(banner.into())
}

/// Os problemas. Com uma janelinha aberta, ficam embaixo, longe do X e do Salvar.
pub fn alerts(app: &App, in_dialog: bool) -> Option<El<'_>> {
    let (shown, more) = app.alerts().shown();
    if shown.is_empty() {
        return None;
    }
    let cards = shown.iter().map(|id| {
        let text = id.text();
        let mut body = column![
            theme::bold(text.title, 14.0),
            theme::body(text.why, 13.0).color(MUTED),
            theme::body(text.fix, 13.0).color(INK),
        ]
        .spacing(4)
        .width(Length::Fill);
        if text.report {
            body = body.push(container(export(app, false)).padding(Padding::ZERO.top(6)));
        }
        let close = icon_button(Icon::X, 16.0, 24.0, MUTED);
        let close = close.on_press(Message::from(Action::CloseAlert(*id)));
        let card = row![icon(Icon::Alert, 18.0, PINK), body, close].spacing(10);
        // Clicar no texto não pode clicar no que está atrás.
        opaque(
            container(card)
                .padding(12)
                .style(floating(ALERT_BG, ALERT_LINE, 12.0)),
        )
    });
    let mut all = column(cards).spacing(10).width(380).align_x(Alignment::End);
    if more > 0 {
        let text = format!("E mais {more}: feche um pra ver.");
        let text = theme::body(text, 12.0).color(MUTED);
        let badge = container(text)
            .padding(sides(2.0, 10.0))
            .style(surface(ALERT_BG, None, PILL));
        all = all.push(opaque(badge));
    }
    let place = container(all).padding(16);
    let place = if in_dialog {
        place.align_left(Length::Fill).align_bottom(Length::Fill)
    } else {
        place
            .padding(Padding::new(16.0).top(72))
            .align_right(Length::Fill)
            .align_top(Length::Fill)
    };
    Some(place.into())
}

/// O problema de conexão com o grupo: um por vez, o que mais explica o resto.
pub fn notice(app: &App) -> Option<El<'_>> {
    let notice = app
        .net
        .notice()
        .filter(|_| app.screen() == Screen::Channels)?;
    let (color, back, line) = if notice.calm {
        (AMBER, SIDE, LINE)
    } else {
        (PINK, ALERT_BG, ALERT_LINE)
    };
    let buttons = notice.actions.iter().enumerate().map(|(i, action)| {
        let face = if i == 0 {
            Face::new(JAMBO, PILL).line(JAMBO).text(WHITE)
        } else {
            Face::bare(PILL).line(LINE).text(INK)
        };
        Press::new(Line::new(action.label(), 13.0).font(BOLD), face)
            .height(32.0)
            .padding(sides(0.0, 14.0))
            .on_press(Message::from(Action::Notice(*action)))
            .into()
    });
    let body = column![
        theme::bold(notice.title, 14.0),
        theme::body(notice.text, 13.0).color(MUTED),
        container(row(buttons).spacing(8).wrap()).padding(Padding::ZERO.top(8)),
    ]
    .spacing(4)
    .width(Length::Fill);
    let close = icon_button(Icon::X, 18.0, 26.0, MUTED);
    let close = close.on_press(Message::from(Action::DismissNotice));
    let card = row![icon(Icon::Alert, 20.0, color), body, close].spacing(12);
    let card = container(card)
        .width(460)
        .padding(14)
        .style(floating(back, line, 12.0));
    let place = container(opaque(card))
        .center_x(Length::Fill)
        .align_top(Length::Fill)
        .padding(Padding::new(16.0).top(76));
    Some(place.into())
}
