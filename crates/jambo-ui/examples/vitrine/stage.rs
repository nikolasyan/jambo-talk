//! Desenha a tela sem abrir janela nenhuma, com a mesma placa de vídeo e o mesmo código da
//! janela de verdade.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use iced::{
    advanced::{
        clipboard, mouse,
        renderer::Headless,
        widget::{operation::Outcome, Id, Operation},
    },
    futures::{executor::block_on, StreamExt},
    keyboard::{
        self,
        key::{Code, Named, Physical},
        Key,
    },
    window, Event, Point, Rectangle, Size, Vector,
};
use iced_runtime::{
    core::window::RedrawRequest,
    user_interface::{Cache, State, UserInterface},
};
use jambo_ui::{theme, Local, Message};

use super::world::World;

/// Um desenho por vez. Sem placa de vídeo, o desenhista por software do Windows cai de vez em quando
/// com dois juntos (0xc0000005 no GitHub, em 25/12/2026). O app tem uma janela só.
static TURN: Mutex<()> = Mutex::new(());

pub struct Stage {
    renderer: iced::Renderer,
    cache: Cache,
    pub size: Size,
    pub cursor: mouse::Cursor,
    /// O que pôr em volta da tela na hora de desenhar. Os testes usam.
    pub wrap: fn(iced::Element<'_, Message>) -> iced::Element<'_, Message>,
    /// Por último: a vez só passa depois de o desenho se desfazer.
    _turn: MutexGuard<'static, ()>,
}

impl Stage {
    /// `None` se este PC não tem placa que sirva.
    pub fn new(size: Size) -> Option<Self> {
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        for font in theme::fonts() {
            let system = iced::advanced::graphics::text::font_system();
            system.write().ok()?.load_font(font.into());
        }
        let renderer = iced::Renderer::new(theme::BODY, theme::TEXT_SIZE, Some("wgpu"));
        Some(Self {
            renderer: block_on(renderer)?,
            cache: Cache::new(),
            size,
            cursor: mouse::Cursor::Unavailable,
            wrap: |view| view,
            _turn: turn,
        })
    }

    /// Manda os eventos e devolve as mensagens e quando a tela quer ser desenhada de novo.
    pub fn events(&mut self, world: &World, events: &[Event]) -> (Vec<Message>, RedrawRequest) {
        let cache = std::mem::take(&mut self.cache);
        let view = world.ui.view(&world.app);
        let mut ui = UserInterface::build(view, self.size, cache, &mut self.renderer);
        let mut messages = Vec::new();
        let mut paper = clipboard::Null;
        let (state, _) = ui.update(
            events,
            self.cursor,
            &mut self.renderer,
            &mut paper,
            &mut messages,
        );
        self.cache = ui.into_cache();
        let redraw = match state {
            State::Outdated => RedrawRequest::NextFrame,
            State::Updated { redraw_request, .. } => redraw_request,
        };
        (messages, redraw)
    }

    /// O evento que a janela manda antes de cada desenho. Aplica o que a tela responder.
    pub fn frame(&mut self, world: &mut World) -> RedrawRequest {
        let now = Event::Window(window::Event::RedrawRequested(Instant::now()));
        let (messages, redraw) = self.events(world, &[now]);
        messages.into_iter().for_each(|m| world.send(m));
        redraw
    }

    /// Esquece o foco e a rolagem: vai mostrar outra tela.
    pub fn forget(&mut self) {
        self.cache = Cache::new();
    }

    /// Aperta e solta uma tecla.
    pub fn key(&mut self, world: &mut World, key: Named) {
        self.key_with(world, key, keyboard::Modifiers::empty());
    }

    pub fn key_with(&mut self, world: &mut World, key: Named, modifiers: keyboard::Modifiers) {
        let code = match key {
            Named::Enter => Code::Enter,
            Named::F9 => Code::F9,
            Named::F10 => Code::F10,
            Named::ContextMenu => Code::ContextMenu,
            Named::AudioVolumeUp => Code::AudioVolumeUp,
            _ => Code::Escape,
        };
        let (key, physical_key) = (Key::Named(key), Physical::Code(code));
        let location = keyboard::Location::Standard;
        let pressed = keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key.clone(),
            physical_key,
            location,
            modifiers,
            text: None,
            repeat: false,
        };
        let released = keyboard::Event::KeyReleased {
            key: key.clone(),
            modified_key: key,
            physical_key,
            location,
            modifiers,
        };
        for event in [pressed, released] {
            let (messages, _) = self.events(world, &[Event::Keyboard(event)]);
            messages.into_iter().for_each(|m| world.send(m));
        }
        self.tasks(world);
    }

    /// Tab, ou Shift+Tab.
    pub fn tab(&mut self, world: &mut World, back: bool) {
        world.send(Local::Step { back });
        self.tasks(world);
    }

    /// Faz o que a tela pediu ao iced: mudar o foco, rolar.
    pub fn tasks(&mut self, world: &mut World) {
        for task in std::mem::take(&mut world.tasks) {
            let Some(mut actions) = iced_runtime::task::into_stream(task) else {
                continue;
            };
            // Uma de cada vez: a próxima pode esperar a resposta desta.
            while let Some(action) = block_on(actions.next()) {
                match action {
                    iced_runtime::Action::Widget(operation) => self.operate(world, operation),
                    iced_runtime::Action::Output(message) => world.send(message),
                    _ => {}
                }
            }
        }
    }

    /// Tudo o que está escrito na tela.
    pub fn texts(&mut self, world: &World) -> Vec<String> {
        let all = self.placed(world);
        all.into_iter().map(|(_, text)| text).collect()
    }

    /// Cada texto da tela e o lugar dele, que numa lista rolada é o do conteúdo.
    pub fn placed(&mut self, world: &World) -> Vec<(Rectangle, String)> {
        let all = Texts::default();
        self.operate(world, Box::new(Read(Arc::clone(&all))));
        let all = all.lock().expect("ninguém mais usa");
        all.clone()
    }

    pub fn operate(&mut self, world: &World, first: Box<dyn Operation>) {
        let cache = std::mem::take(&mut self.cache);
        let view = world.ui.view(&world.app);
        let mut ui = UserInterface::build(view, self.size, cache, &mut self.renderer);
        let mut next = Some(first);
        while let Some(mut operation) = next.take() {
            ui.operate(&self.renderer, operation.as_mut());
            if let Outcome::Chain(more) = operation.finish() {
                next = Some(more);
            }
        }
        self.cache = ui.into_cache();
    }

    pub fn click(&mut self, world: &mut World, at: Point) {
        self.click_with(world, at, mouse::Button::Left);
    }

    pub fn click_with(&mut self, world: &mut World, at: Point, button: mouse::Button) {
        let press = mouse::Event::ButtonPressed(button);
        self.mouse(world, at, &[press, mouse::Event::ButtonReleased(button)]);
    }

    /// Leva o mouse até o ponto e faz o resto lá.
    pub fn mouse(&mut self, world: &mut World, at: Point, events: &[mouse::Event]) {
        self.cursor = mouse::Cursor::Available(at);
        let moved = mouse::Event::CursorMoved { position: at };
        for event in std::iter::once(moved).chain(events.iter().copied()) {
            let (messages, _) = self.events(world, &[Event::Mouse(event)]);
            messages.into_iter().for_each(|m| world.send(m));
        }
        self.tasks(world);
    }

    /// Desce a lista que está no meio da janela.
    pub fn scroll(&mut self, world: &mut World, by: f32) {
        let middle = Point::new(self.size.width / 2.0, self.size.height / 2.0);
        self.scroll_at(world, middle, Vector::new(0.0, by));
    }

    /// Rola a lista que está neste ponto.
    pub fn scroll_at(&mut self, world: &mut World, at: Point, by: Vector) {
        let (x, y) = (-by.x, -by.y);
        let delta = mouse::ScrollDelta::Pixels { x, y };
        self.mouse(world, at, &[mouse::Event::WheelScrolled { delta }]);
        self.cursor = mouse::Cursor::Unavailable;
    }

    /// A imagem da tela, em RGBA.
    pub fn picture(&mut self, world: &mut World, scale: f32) -> (Size<u32>, Vec<u8>) {
        // Umas vezes, pra o que depende do tamanho da vez anterior se acertar e o que entra
        // deslizando chegar.
        for _ in 0..8 {
            self.frame(world);
            std::thread::sleep(Duration::from_millis(100));
        }
        self.snap(world, scale)
    }

    /// A imagem, do jeito que está agora.
    pub fn snap(&mut self, world: &World, scale: f32) -> (Size<u32>, Vec<u8>) {
        let cache = std::mem::take(&mut self.cache);
        let view = (self.wrap)(world.ui.view(&world.app));
        let mut ui = UserInterface::build(view, self.size, cache, &mut self.renderer);
        let style = iced::advanced::renderer::Style {
            text_color: theme::INK,
        };
        // Os menus que ficam por cima só ganham lugar aqui.
        let now = Event::Window(window::Event::RedrawRequested(Instant::now()));
        let (renderer, mut paper) = (&mut self.renderer, clipboard::Null);
        let _ = ui.update(&[now], self.cursor, renderer, &mut paper, &mut Vec::new());
        ui.draw(&mut self.renderer, &theme::theme(), &style, self.cursor);
        self.cache = ui.into_cache();
        let size = Size::new(
            (self.size.width * scale).round() as u32,
            (self.size.height * scale).round() as u32,
        );
        let rgba = self.renderer.screenshot(size, scale, theme::BG);
        (size, rgba)
    }
}

type Texts = Arc<Mutex<Vec<(Rectangle, String)>>>;

struct Read(Texts);

impl Operation for Read {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
        let mut all = self.0.lock().expect("ninguém mais usa");
        all.push((bounds, text.to_owned()));
    }
}
