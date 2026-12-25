//! A janela: mostra as telas, passa pro programa o que a pessoa fez e cuida de aparecer,
//! esconder e fechar.

use std::{
    cell::RefCell,
    sync::{atomic::Ordering::Relaxed, Arc},
};

use iced::{
    futures::channel::mpsc::{unbounded, UnboundedReceiver},
    window, Element, Subscription, Task,
};
use jambo_app::Action;
use jambo_pc::only_one::OnlyOne;
use jambo_ui::{theme, Message as Screens};

use crate::{
    mail::{mail, Inbox, Mail},
    outside::Windows,
    program::{Order, Program},
};

#[derive(Debug, Clone)]
enum Message {
    Screens(Screens),
    /// Há recado das outras threads.
    Mail,
    Opened(window::Id),
    /// O número da janela no Windows.
    Known(u64),
    /// Clicaram no X.
    CloseAsked,
}

/// O fio que acorda a thread das telas.
pub struct Bell(UnboundedReceiver<()>);

/// Os recados, já ligados à janela que ainda vai abrir.
pub fn connect() -> (Mail, Inbox, Bell) {
    let (ring, bell) = unbounded();
    let (mail, inbox) = mail(move || {
        let _ = ring.unbounded_send(());
    });
    (mail, inbox, Bell(bell))
}

pub struct Settings {
    pub windows: Arc<Windows>,
    /// O desenho da janela, em RGBA, e o lado.
    pub icon: Option<(Vec<u8>, u32)>,
    /// Há ícone na bandeja: fechar a janela só esconde.
    pub tray: bool,
    /// Começa na bandeja.
    pub hidden: bool,
    /// Fora da vista e sem pegar o foco, pra testar.
    pub apart: bool,
    /// Enquanto existir, abrir o app de novo só mostra esta janela.
    pub door: Option<OnlyOne>,
}

struct Shell {
    program: Program,
    windows: Arc<Windows>,
    tray: bool,
    window: Option<window::Id>,
    /// Já escondi a janela pra fechar.
    leaving: bool,
    /// Pediram pra mostrar antes de a janela existir.
    early: bool,
    door: Option<OnlyOne>,
}

/// Abre a janela e fica nela até o app fechar.
pub fn run(program: Program, bell: Bell, settings: Settings) -> iced::Result {
    let Settings {
        windows,
        icon,
        tray,
        hidden,
        apart,
        door,
    } = settings;
    let icon = icon.and_then(|(rgba, side)| window::icon::from_rgba(rgba, side, side).ok());
    let position = match apart {
        true => window::Position::Specific(iced::Point::new(-8000.0, -8000.0)),
        false => window::Position::Centered,
    };
    let shape = window::Settings {
        size: theme::WINDOW,
        min_size: Some(theme::WINDOW_MIN),
        position,
        visible: !hidden && !apart,
        icon,
        exit_on_close_request: false,
        ..window::Settings::default()
    };
    let shell = Shell {
        program,
        windows,
        tray,
        window: None,
        leaving: false,
        early: false,
        door,
    };
    // O iced pede uma função que se possa chamar de novo, mas só chama uma vez.
    let once = RefCell::new(Some((shell, bell)));
    let boot = move || {
        let (mut shell, bell) = once.take().expect("o iced abriu o app duas vezes");
        let bell = Task::stream(bell.0).map(|()| Message::Mail);
        shell.program.set_shown(!hidden);
        shell.program.collect();
        let first = shell.follow();
        (shell, Task::batch([bell, first]))
    };
    let mut app = iced::application(boot, Shell::update, Shell::view)
        .title("Jambo Talk")
        .theme(|_: &Shell| theme::theme())
        .default_font(theme::BODY)
        .window(shape)
        .antialiasing(false)
        .exit_on_close_request(false)
        .subscription(Shell::subscription);
    for font in theme::fonts() {
        app = app.font(font);
    }
    app.run()
}

impl Shell {
    fn view(&self) -> Element<'_, Message> {
        let screens = self.program.ui.view(&self.program.app);
        screens.map(Message::Screens)
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            self.program.ui.subscription().map(Message::Screens),
            window::open_events().map(Message::Opened),
            window::close_requests().map(|_| Message::CloseAsked),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Screens(message) => self.program.send(message),
            Message::Mail => self.program.collect(),
            Message::Opened(id) => {
                self.window = Some(id);
                self.program.window_ready();
                // A prova do instalador procura esta linha: não mude o texto.
                tracing::info!("Jambo Talk pronto");
                let known = window::raw_id::<Message>(id).map(Message::Known);
                let show = match std::mem::take(&mut self.early) {
                    true => self.mode(window::Mode::Windowed),
                    false => Task::none(),
                };
                return Task::batch([known, show]);
            }
            Message::Known(number) => self.windows.window.store(number as isize, Relaxed),
            Message::CloseAsked if self.tray => {
                self.program.set_shown(false);
                let after = self.follow();
                return Task::batch([self.mode(window::Mode::Hidden), after]);
            }
            // Sem a bandeja, uma janela escondida não teria como voltar.
            Message::CloseAsked => {
                self.program.act(Action::Quit);
                self.program.collect();
            }
        }
        self.follow()
    }

    fn mode(&self, mode: window::Mode) -> Task<Message> {
        match self.window {
            Some(id) => window::set_mode(id, mode),
            None => Task::none(),
        }
    }

    /// O que o programa quer da janela depois de cada mudança.
    fn follow(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        // Saindo, este app não responde mais por quem abrir outro.
        let door = self.door.take_if(|_| self.program.is_closing());
        let was_open = door.is_some();
        drop(door);
        for order in std::mem::take(&mut self.program.orders) {
            match order {
                // Abriram de novo no instante em que ele começou a sair, e o outro já foi embora
                // achando que esta janela ia aparecer.
                Order::Show if was_open => open_another(),
                Order::Show if self.program.is_closing() => {}
                Order::Show => {
                    self.program.set_shown(true);
                    if let Some(id) = self.window {
                        tasks.push(window::set_mode(id, window::Mode::Windowed));
                        tasks.push(window::minimize(id, false));
                        tasks.push(window::gain_focus(id));
                    } else {
                        self.early = true;
                    }
                }
                Order::Close => tasks.push(iced::exit()),
            }
        }
        if self.program.is_closing() && !std::mem::replace(&mut self.leaving, true) {
            // A despedida leva um instante, e a pessoa não precisa ver.
            tasks.insert(0, self.mode(window::Mode::Hidden));
        }
        tasks.push(self.program.take_tasks().map(Message::Screens));
        Task::batch(tasks)
    }
}

/// Abre outro no lugar deste, que espera ele sair.
fn open_another() {
    let opened = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).spawn());
    if let Err(err) = opened {
        tracing::error!("não consegui abrir o app de novo: {err}");
    }
}
