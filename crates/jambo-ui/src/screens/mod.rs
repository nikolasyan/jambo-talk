//! As telas, uma por assunto. Só leem o `App` e o estado de tela da `Ui`.

mod alerts;
mod brand;
mod call;
mod channels;
mod dialogs;
mod export;
pub mod parts;
mod settings;
mod start;

use iced::{
    widget::{column, container, stack},
    Length,
};
use jambo_app::{App, Screen};

use self::parts::{opt, El};
use crate::{
    theme::{surface, BG},
    ui::{Dialog, Local, Menu, Ui, WINDOW},
    widgets::{anchor::Place, scene::Scene, shade::Shield, spot::Spot, Anchor},
};

impl Ui {
    /// A tela inteira, do jeito que o `App` está.
    pub fn view<'a>(&'a self, app: &'a App) -> El<'a> {
        let dialogs = self.dialogs(app);
        let locked = !dialogs.is_empty();
        let screen = match app.screen() {
            Screen::Loading => start::loading(self, app),
            Screen::Fatal => start::fatal(app),
            Screen::Start => start::start(self, app),
            Screen::Diagnostics => start::diagnostics(self, app),
            Screen::Channels => channels::channels(self, app),
        };
        let screen = column![opt(alerts::banner(app)), screen]
            .width(Length::Fill)
            .height(Length::Fill);
        let free = (!locked).then(|| alerts::alerts(app, false)).flatten();
        let base = stack![screen, opt(alerts::notice(app)), opt(free)]
            .width(Length::Fill)
            .height(Length::Fill);
        let volume = match &self.menu {
            Some(Menu::Volume { id, name, of, at }) => {
                Some((dialogs::volume(app, id, name, *of), Place::At(*at)))
            }
            _ => None,
        };
        let (menu, place) = volume.map_or((None, Place::Above), |(m, p)| (Some(m), p));
        let base = Anchor::new(base, menu, place, Local::CloseMenu.into());

        let mut layers = vec![Shield::new(base, locked).into()];
        let count = dialogs.len();
        for (i, dialog) in dialogs.into_iter().enumerate() {
            layers.push(Shield::new(dialog, i + 1 < count).into());
        }
        if locked {
            layers.push(opt(alerts::alerts(app, true)));
        }
        let flying = self.jambos.flying() && !self.still();
        let front = Scene::new(|_, now| self.jambos.front(now), flying);
        let alarm = self.alarm(std::time::Instant::now());
        layers.push(
            front
                .alarm(alarm.map(|at| (at, Local::Alarm.into())))
                .into(),
        );
        let all = container(stack(layers))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(surface(BG, None, 0.0));
        Spot::new(all, WINDOW.into(), self.places.clone(), None).into()
    }

    /// As janelinhas abertas, de baixo pra cima.
    fn dialogs<'a>(&'a self, app: &'a App) -> Vec<El<'a>> {
        let mut all = Vec::new();
        match &self.dialog {
            Some(Dialog::Name(form)) => all.push(dialogs::name(app, form)),
            Some(Dialog::Profile(person)) => all.push(dialogs::profile(self, app, person)),
            Some(Dialog::Member(id)) => {
                let member = app.members.iter().find(|m| m.id == *id);
                all.extend(member.map(|m| dialogs::member(self, app, m)));
            }
            Some(Dialog::Links { numbers }) => all.push(dialogs::links(self, app, *numbers)),
            None => {}
        }
        if let Some((picker, share)) = app.call.picker.as_ref().zip(self.share) {
            all.push(dialogs::picker(self, picker, share));
        }
        if let Some(settings) = &self.settings {
            all.push(settings::settings(self, app, settings));
        }
        all
    }
}
