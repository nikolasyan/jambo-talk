//! "Exportar diagnóstico", com o resultado embaixo.

use iced::{widget::column, Alignment};
use jambo_app::{Action, App};

use super::parts::{sides, with_icon, El};
use crate::{
    art::Icon,
    theme::{self, *},
    ui::Message,
    widgets::{Face, Line, Press},
};

pub fn export<'a>(app: &App, centered: bool) -> El<'a> {
    let busy = app.export.busy();
    let label = if busy {
        "Juntando…"
    } else {
        "Exportar diagnóstico"
    };
    let label = with_icon(Icon::Download, 16.0, 8.0, Line::new(label, 13.0).font(BOLD));
    let button = Press::new(label, Face::bare(PILL).line(LINE).text(INK))
        .height(34.0)
        .padding(sides(0.0, 14.0))
        .on_press((!busy).then(|| Message::from(Action::ExportDiagnostics)));
    let align = if centered {
        Alignment::Center
    } else {
        Alignment::Start
    };
    let mut all = column![button].spacing(6).align_x(align);
    if let Some(result) = &app.export.result {
        let (text, color) = match result {
            Ok(file) => (format!("Pronto: {file}, na pasta Downloads."), MUTED),
            Err(why) => (format!("{why}. Confira se há espaço no disco e se a pasta Downloads existe, e tente de novo."), PINK),
        };
        all = all.push(theme::body(text, 13.0).color(color).align_x(align));
    }
    all.into()
}
