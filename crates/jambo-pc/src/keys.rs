//! A tecla de falar, que vale com um jogo na frente.
//!
//! Do teclado, ela fica reservada pro app enquanto ele a segura. Dos botões laterais do mouse,
//! o app só olha: o clique continua chegando no jogo.

use std::{
    cell::RefCell,
    sync::mpsc::{channel, Receiver, Sender},
    thread::JoinHandle,
    time::Duration,
};

use windows::Win32::{
    Foundation::{
        ERROR_HOTKEY_ALREADY_REGISTERED, ERROR_INVALID_HOOK_HANDLE, LPARAM, LRESULT, WPARAM,
    },
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, MapVirtualKeyW, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
            MAPVK_VSC_TO_VK_EX, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
            VIRTUAL_KEY, VK_ADD, VK_CAPITAL, VK_DECIMAL, VK_DELETE, VK_DIVIDE, VK_DOWN, VK_END,
            VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT, VK_LEFT, VK_MULTIPLY, VK_NEXT, VK_NUMLOCK,
            VK_NUMPAD0, VK_PAUSE, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SCROLL, VK_SNAPSHOT,
            VK_SUBTRACT, VK_UP, VK_XBUTTON1, VK_XBUTTON2,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GetMessageW, KillTimer, PeekMessageW, PostThreadMessageW, SetTimer,
            SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE,
            WH_MOUSE_LL, WM_APP, WM_HOTKEY, WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP,
        },
    },
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error("outro programa já usa essa tecla")]
    Taken,
    #[error("este teclado não tem essa tecla")]
    Unknown,
    #[error("o Windows não respondeu a tempo")]
    NoAnswer,
    #[error("o Windows recusou a tecla: {0}")]
    Other(String),
}

/// O que se segura pra falar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Board(HOT_KEY_MODIFIERS, VIRTUAL_KEY),
    Mouse(VIRTUAL_KEY),
}

impl Key {
    /// `F8`, `Shift+KeyV`, `Mouse4`: os nomes que o navegador dava, pela posição no teclado.
    fn parse(name: &str) -> Option<Self> {
        match name {
            "Mouse4" => return Some(Self::Mouse(VK_XBUTTON1)),
            "Mouse5" => return Some(Self::Mouse(VK_XBUTTON2)),
            _ => {}
        }
        let mut parts = name.split('+').rev();
        let key = virtual_key(parts.next()?)?;
        let mut held = HOT_KEY_MODIFIERS(0);
        for part in parts {
            held |= match part {
                "Control" => MOD_CONTROL,
                "Alt" => MOD_ALT,
                "Shift" => MOD_SHIFT,
                "Super" => MOD_WIN,
                _ => return None,
            };
        }
        Some(Self::Board(held, key))
    }

    fn is_down(self) -> bool {
        let (Self::Board(_, key) | Self::Mouse(key)) = self;
        // O bit de cima diz se está apertada agora.
        unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
    }
}

/// As teclas de símbolo e letra vêm pela posição: o Windows diz o que há ali neste teclado.
fn virtual_key(code: &str) -> Option<VIRTUAL_KEY> {
    let number = |prefix: &str, most: u16| {
        let n: u16 = code.strip_prefix(prefix)?.parse().ok()?;
        (n <= most).then_some(n)
    };
    if let Some(n) = number("Numpad", 9) {
        return Some(VIRTUAL_KEY(VK_NUMPAD0.0 + n));
    }
    if let Some(n) = number("F", 24).filter(|n| *n > 0) {
        return Some(VIRTUAL_KEY(VK_F1.0 + n - 1));
    }
    let fixed = match code {
        "ArrowUp" => VK_UP,
        "ArrowDown" => VK_DOWN,
        "ArrowLeft" => VK_LEFT,
        "ArrowRight" => VK_RIGHT,
        "Home" => VK_HOME,
        "End" => VK_END,
        "PageUp" => VK_PRIOR,
        "PageDown" => VK_NEXT,
        "Insert" => VK_INSERT,
        "Delete" => VK_DELETE,
        "NumpadAdd" => VK_ADD,
        "NumpadSubtract" => VK_SUBTRACT,
        "NumpadMultiply" => VK_MULTIPLY,
        "NumpadDivide" => VK_DIVIDE,
        "NumpadDecimal" => VK_DECIMAL,
        "NumpadEnter" => VK_RETURN,
        "NumLock" => VK_NUMLOCK,
        "ScrollLock" => VK_SCROLL,
        "CapsLock" => VK_CAPITAL,
        "PrintScreen" => VK_SNAPSHOT,
        "Pause" => VK_PAUSE,
        "Escape" => VK_ESCAPE,
        _ => {
            let key = unsafe { MapVirtualKeyW(position(code)?, MAPVK_VSC_TO_VK_EX) };
            return u16::try_from(key)
                .ok()
                .filter(|key| *key != 0)
                .map(VIRTUAL_KEY);
        }
    };
    Some(fixed)
}

/// Onde a tecla fica no teclado (o código de varredura).
fn position(code: &str) -> Option<u32> {
    const ROWS: [(u32, &str); 4] = [
        (0x02, "1234567890"),
        (0x10, "QWERTYUIOP"),
        (0x1E, "ASDFGHJKL"),
        (0x2C, "ZXCVBNM"),
    ];
    if let Some(name) = code
        .strip_prefix("Key")
        .or_else(|| code.strip_prefix("Digit"))
    {
        let mut rows = ROWS.iter();
        return rows.find_map(|(first, row)| {
            let at = row.find(name).filter(|_| name.len() == 1)?;
            Some(first + at as u32)
        });
    }
    Some(match code {
        "Minus" => 0x0C,
        "Equal" => 0x0D,
        "Backspace" => 0x0E,
        "Tab" => 0x0F,
        "BracketLeft" => 0x1A,
        "BracketRight" => 0x1B,
        "Enter" => 0x1C,
        "Semicolon" => 0x27,
        "Quote" => 0x28,
        "Backquote" => 0x29,
        "Backslash" => 0x2B,
        "Comma" => 0x33,
        "Period" => 0x34,
        "Slash" => 0x35,
        "Space" => 0x39,
        "IntlBackslash" => 0x56,
        "IntlRo" => 0x73,
        "IntlYen" => 0x7D,
        "NumpadComma" => 0x7E,
        _ => return None,
    })
}

enum Order {
    Hold(Key, Sender<Result<(), KeyError>>),
    Release(Sender<Result<(), KeyError>>),
    Check,
    Quit,
}

/// Quanto esperar pelo Windows: na prática ele responde na hora.
const PATIENCE: Duration = Duration::from_secs(3);
/// De quanto em quanto tempo ver se a tecla do teclado foi solta: o Windows só avisa o aperto.
const LOOK_MS: u32 = 10;
/// De quanto em quanto tempo conferir se o gancho do mouse ainda vê o botão.
const WATCH_MS: u32 = 100;
/// Acorda a thread pra ler os pedidos.
const WAKE: u32 = WM_APP + 1;
const HOTKEY: i32 = 1;

/// Segura uma tecla por vez. Soltar solta a tecla.
pub struct Keys {
    orders: Sender<Order>,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Keys {
    /// `on_key` recebe `true` ao apertar e `false` ao soltar. Roda na thread da tecla, que
    /// também é por onde o mouse passa: tem que voltar na hora.
    pub fn start(on_key: impl Fn(bool) + Send + 'static) -> Result<Self, KeyError> {
        let (orders, inbox) = channel();
        let (ready, started) = channel();
        let thread = std::thread::Builder::new()
            .name("tecla-de-falar".into())
            .spawn(move || {
                // Olhar a fila uma vez faz o Windows criar ela: antes disso, avisos se perdem.
                let mut message = MSG::default();
                unsafe {
                    let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
                    let _ = ready.send(GetCurrentThreadId());
                }
                Desk::new(Box::new(on_key)).run(&inbox);
            })
            .map_err(|e| KeyError::Other(e.to_string()))?;
        let thread_id = started
            .recv_timeout(PATIENCE)
            .map_err(|_| KeyError::NoAnswer)?;
        Ok(Self {
            orders,
            thread_id,
            thread: Some(thread),
        })
    }

    /// Troca a tecla. Se não der, nenhuma fica segura.
    pub fn hold(&self, name: &str) -> Result<(), KeyError> {
        let key = Key::parse(name).ok_or(KeyError::Unknown);
        // Mesmo com um nome que não existe, a de antes sai.
        let released = self.ask(Order::Release);
        let key = key?;
        released?;
        self.ask(|answer| Order::Hold(key, answer))
    }

    /// Solta a tecla. Se ela estava apertada, o `on_key(false)` vem antes de voltar.
    pub fn release(&self) -> Result<(), KeyError> {
        self.ask(Order::Release)
    }

    /// Pergunta ao Windows se a tecla segue apertada. A resposta vem pelo `on_key`.
    pub fn check(&self) {
        self.tell(Order::Check);
    }

    fn ask(
        &self,
        order: impl FnOnce(Sender<Result<(), KeyError>>) -> Order,
    ) -> Result<(), KeyError> {
        let (answer, result) = channel();
        self.tell(order(answer));
        result
            .recv_timeout(PATIENCE)
            .unwrap_or(Err(KeyError::NoAnswer))
    }

    fn tell(&self, order: Order) {
        let _ = self.orders.send(order);
        let woke = unsafe { PostThreadMessageW(self.thread_id, WAKE, WPARAM(0), LPARAM(0)) };
        if let Err(err) = woke {
            tracing::warn!("a thread da tecla de falar não acordou: {err}");
        }
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        self.tell(Order::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// O que a thread segura agora.
struct Desk {
    on_key: Box<dyn Fn(bool)>,
    held: Option<Held>,
    down: bool,
}

enum Held {
    Board(Key),
    Mouse(Mouse),
}

struct Mouse {
    key: Key,
    hook: HHOOK,
    /// O relógio da conferência. Zero se o Windows não deu um.
    timer: usize,
    watch: Watch,
}

impl Held {
    fn key(&self) -> Key {
        match self {
            Self::Board(key) => *key,
            Self::Mouse(mouse) => mouse.key,
        }
    }
}

/// Percebe quando o gancho do mouse parou de ver. Se o PC engasga, o Windows solta o gancho sem
/// avisar, e a tecla de falar ficaria muda. Aqui se compara o que ele viu com o que o Windows
/// diz do botão.
struct Watch {
    /// O botão já estava apertado quando a tecla foi pedida: esse aperto não conta.
    before: bool,
    /// O Windows confirmou o aperto de agora. Sem isso, outro programa pode estar escondendo o
    /// botão do Windows, e quem tem razão é o gancho.
    confirmed: bool,
    /// Na olhada de antes os dois discordavam, e o Windows dizia isto. Só vale com duas seguidas
    /// iguais: uma pode ser o meio de um clique.
    odd: Option<bool>,
}

impl Watch {
    fn new(pressed: bool) -> Self {
        Self {
            before: pressed,
            confirmed: false,
            odd: None,
        }
    }

    /// `down` é o que o gancho viu, e `pressed` o que o Windows diz. `Some`: o gancho perdeu a
    /// mudança, e este é o estado certo.
    fn look(&mut self, down: bool, pressed: bool) -> Option<bool> {
        self.before &= pressed && !down;
        self.confirmed = down && (pressed || self.confirmed);
        let missed = match down {
            true => !pressed && self.confirmed,
            false => pressed && !self.before,
        };
        let before = std::mem::replace(&mut self.odd, missed.then_some(pressed));
        if !missed || before != Some(pressed) {
            return None;
        }
        self.odd = None;
        Some(pressed)
    }
}

thread_local! {
    /// O botão que o gancho procura, e o que ele viu. O Windows chama o gancho nesta mesma
    /// thread.
    static WATCHED: RefCell<Option<(u16, Vec<bool>)>> = const { RefCell::new(None) };
}

impl Desk {
    fn new(on_key: Box<dyn Fn(bool)>) -> Self {
        Self {
            on_key,
            held: None,
            down: false,
        }
    }

    fn run(mut self, inbox: &Receiver<Order>) {
        let mut message = MSG::default();
        // Volta 0 no fim e -1 num erro.
        while unsafe { GetMessageW(&mut message, None, 0, 0).0 } > 0 {
            match message.message {
                WM_HOTKEY if matches!(self.held, Some(Held::Board(_))) => {
                    self.set(true);
                    unsafe { SetTimer(None, 0, LOOK_MS, None) };
                }
                WM_TIMER if self.is_watch(message.wParam.0) => self.watch(),
                WM_TIMER => {
                    let held = self.held.as_ref();
                    let board = held.filter(|held| matches!(held, Held::Board(_)));
                    if !board.is_some_and(|held| held.key().is_down()) {
                        let _ = unsafe { KillTimer(None, message.wParam.0) };
                        if board.is_some() {
                            self.set(false);
                        }
                    }
                }
                WAKE => {}
                _ => continue,
            }
            for down in seen() {
                self.set(down);
            }
            while let Ok(order) = inbox.try_recv() {
                match order {
                    Order::Hold(key, answer) => {
                        let _ = answer.send(self.hold(key));
                    }
                    Order::Release(answer) => {
                        let _ = answer.send(self.release());
                    }
                    Order::Check => {
                        self.down = self.held.as_ref().is_some_and(|held| held.key().is_down());
                        (self.on_key)(self.down);
                    }
                    Order::Quit => {
                        let _ = self.release();
                        return;
                    }
                }
            }
        }
        let _ = self.release();
    }

    fn set(&mut self, down: bool) {
        if std::mem::replace(&mut self.down, down) != down {
            (self.on_key)(down);
        }
    }

    fn is_watch(&self, timer: usize) -> bool {
        matches!(&self.held, Some(Held::Mouse(mouse)) if mouse.timer == timer)
    }

    /// Confere o gancho do mouse e, se ele parou de ver, põe outro no lugar.
    fn watch(&mut self) {
        let Some(Held::Mouse(mouse)) = &mut self.held else {
            return;
        };
        let Some(down) = mouse.watch.look(self.down, mouse.key.is_down()) else {
            return;
        };
        match hook() {
            Ok(new) => {
                // O de antes já não valia: tanto faz se o Windows ainda o conhece.
                let _ = unsafe { UnhookWindowsHookEx(std::mem::replace(&mut mouse.hook, new)) };
                tracing::warn!("o Windows soltou o gancho do mouse: pus outro");
            }
            // A conferência segue avisando do botão, só que um pouco depois.
            Err(err) => tracing::warn!("o gancho do mouse parou e não voltou: {err}"),
        }
        self.set(down);
    }

    fn hold(&mut self, key: Key) -> Result<(), KeyError> {
        self.release()?;
        self.held = Some(match key {
            Key::Board(held, code) => {
                let asked =
                    unsafe { RegisterHotKey(None, HOTKEY, held | MOD_NOREPEAT, u32::from(code.0)) };
                asked.map_err(|err| {
                    if err.code() == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() {
                        KeyError::Taken
                    } else {
                        KeyError::Other(err.message())
                    }
                })?;
                Held::Board(key)
            }
            Key::Mouse(code) => {
                let button = if code == VK_XBUTTON1 { 1 } else { 2 };
                WATCHED.with_borrow_mut(|watched| *watched = Some((button, Vec::new())));
                let hook = hook().map_err(|e| KeyError::Other(e.message()))?;
                let timer = unsafe { SetTimer(None, 0, WATCH_MS, None) };
                if timer == 0 {
                    tracing::warn!("não vou saber se o Windows soltar o gancho do mouse");
                }
                Held::Mouse(Mouse {
                    key,
                    hook,
                    timer,
                    watch: Watch::new(key.is_down()),
                })
            }
        });
        Ok(())
    }

    fn release(&mut self) -> Result<(), KeyError> {
        self.set(false);
        let result = match &self.held {
            None => return Ok(()),
            Some(Held::Board(_)) => unsafe { UnregisterHotKey(None, HOTKEY) },
            Some(Held::Mouse(mouse)) => {
                WATCHED.with_borrow_mut(Option::take);
                let _ = unsafe { KillTimer(None, mouse.timer) };
                match unsafe { UnhookWindowsHookEx(mouse.hook) } {
                    // O Windows já tinha soltado por conta própria.
                    Err(err) if err.code() == ERROR_INVALID_HOOK_HANDLE.to_hresult() => Ok(()),
                    result => result,
                }
            }
        };
        // Se o Windows não soltou, continua sendo nossa: dá pra tentar de novo.
        result.map_err(|e| KeyError::Other(e.message()))?;
        self.held = None;
        Ok(())
    }
}

fn hook() -> windows::core::Result<HHOOK> {
    unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0) }
}

/// O que o gancho viu desde a última vez.
fn seen() -> Vec<bool> {
    WATCHED.with_borrow_mut(|watched| match watched {
        Some((_, seen)) => std::mem::take(seen),
        None => Vec::new(),
    })
}

unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, info: LPARAM) -> LRESULT {
    let kind = message.0 as u32;
    if code >= 0 && (kind == WM_XBUTTONDOWN || kind == WM_XBUTTONUP) {
        // A parte de cima de `mouseData` diz qual botão lateral foi.
        let button = ((*(info.0 as *const MSLLHOOKSTRUCT)).mouseData >> 16) as u16;
        let ours = WATCHED.with_borrow_mut(|watched| match watched {
            Some((wanted, seen)) if *wanted == button => {
                seen.push(kind == WM_XBUTTONDOWN);
                true
            }
            _ => false,
        });
        if ours {
            // Quem avisa é o laço da thread: o gancho não pode atrasar o mouse.
            let _ = PostThreadMessageW(GetCurrentThreadId(), WAKE, WPARAM(0), LPARAM(0));
        }
    }
    // Sempre repassa: o clique continua chegando no jogo.
    CallNextHookEx(None, code, message, info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todo_nome_que_as_telas_gravam_vira_tecla() {
        let mut names: Vec<String> = ('A'..='Z').map(|c| format!("Key{c}")).collect();
        names.extend((0..=9).flat_map(|n| [format!("Digit{n}"), format!("Numpad{n}")]));
        names.extend((1..=24).map(|n| format!("F{n}")));
        for name in [
            "Minus",
            "Equal",
            "BracketLeft",
            "BracketRight",
            "Semicolon",
            "Quote",
            "Backquote",
            "Backslash",
            "Comma",
            "Period",
            "Slash",
            "Space",
            "Tab",
            "Enter",
            "Backspace",
            "IntlBackslash",
            "ArrowUp",
            "Home",
            "PageDown",
            "Insert",
            "NumpadAdd",
            "NumpadEnter",
            "CapsLock",
            "Pause",
        ] {
            names.push(name.into());
        }
        for name in &names {
            assert!(Key::parse(name).is_some(), "{name}");
        }
        // Letras e números caem no próprio código, neste teclado e no americano.
        assert_eq!(virtual_key("KeyV"), Some(VIRTUAL_KEY(b'V'.into())));
        assert_eq!(virtual_key("Digit0"), Some(VIRTUAL_KEY(b'0'.into())));
        assert_eq!(
            Key::parse("Control+Shift+F8"),
            Some(Key::Board(
                MOD_CONTROL | MOD_SHIFT,
                VIRTUAL_KEY(VK_F1.0 + 7)
            ))
        );
        for bad in [
            "",
            "Shift+",
            "Banana",
            "F0",
            "F25",
            "Numpad10",
            "KeyVV",
            "Key",
            "Meta+KeyV",
        ] {
            assert_eq!(Key::parse(bad), None, "{bad}");
        }
    }

    /// Usa F24, que quase nenhum teclado tem, e não aperta nada.
    #[test]
    fn a_tecla_fica_com_um_so_e_solta_de_verdade() {
        let (say, _heard) = channel();
        let again = say.clone();
        let first = Keys::start(move |down| say.send(down).unwrap_or_default()).unwrap();
        let second = Keys::start(move |down| again.send(down).unwrap_or_default()).unwrap();
        let name = "Control+Alt+Shift+F24";
        first.hold(name).unwrap();
        // Pedir a mesma de novo não é "outro programa".
        first.hold(name).unwrap();
        assert_eq!(second.hold(name), Err(KeyError::Taken));
        assert_eq!(second.hold("Banana"), Err(KeyError::Unknown));
        first.release().unwrap();
        first.release().unwrap();
        second.hold(name).unwrap();
        drop(second);
        first.hold(name).unwrap();
        // Um nome que não existe solta a de antes.
        assert_eq!(first.hold("Banana"), Err(KeyError::Unknown));
        let third = Keys::start(|_| {}).unwrap();
        third.hold(name).unwrap();
    }

    #[test]
    fn gancho_do_mouse_que_parou_de_ver_e_percebido() {
        let mut watch = Watch::new(false);
        // Um clique normal: por um instante os dois discordam, e não é nada.
        for (down, pressed) in [(false, false), (false, true), (true, true), (true, false)] {
            assert_eq!(watch.look(down, pressed), None);
        }
        // Apertou e o gancho não viu.
        assert_eq!(watch.look(false, true), None);
        assert_eq!(watch.look(false, true), Some(true));
        // Soltou e ele também não viu.
        assert_eq!(watch.look(true, true), None);
        assert_eq!(watch.look(true, false), None);
        assert_eq!(watch.look(true, false), Some(false));
        assert_eq!(watch.look(false, false), None);
    }

    #[test]
    fn botao_que_outro_programa_esconde_do_windows_segue_valendo() {
        let mut watch = Watch::new(false);
        for _ in 0..10 {
            assert_eq!(watch.look(true, false), None);
        }
    }

    #[test]
    fn botao_apertado_desde_antes_espera_o_proximo_aperto() {
        let mut watch = Watch::new(true);
        for _ in 0..10 {
            assert_eq!(watch.look(false, true), None);
        }
        assert_eq!(watch.look(false, false), None);
        assert_eq!(watch.look(false, true), None);
        assert_eq!(watch.look(false, true), Some(true));
    }

    /// Solta o gancho por fora, como o Windows faz. Não aperta nada.
    #[test]
    fn da_pra_trocar_a_tecla_depois_de_o_windows_soltar_o_gancho() {
        let mut desk = Desk::new(Box::new(|_| {}));
        desk.hold(Key::parse("Mouse5").unwrap()).unwrap();
        let Some(Held::Mouse(mouse)) = &desk.held else {
            panic!("não segurou o botão");
        };
        unsafe { UnhookWindowsHookEx(mouse.hook) }.unwrap();
        desk.hold(Key::parse("Mouse4").unwrap()).unwrap();
        desk.release().unwrap();
    }

    #[test]
    fn perguntar_responde_mesmo_sem_mudar() {
        let (say, heard) = channel();
        let keys = Keys::start(move |down| say.send(down).unwrap_or_default()).unwrap();
        keys.check();
        assert_eq!(heard.recv_timeout(PATIENCE), Ok(false));
        keys.hold("Control+Alt+Shift+F23").unwrap();
        keys.check();
        assert_eq!(heard.recv_timeout(PATIENCE), Ok(false));
        keys.hold("Mouse5").unwrap();
        keys.check();
        assert_eq!(heard.recv_timeout(PATIENCE), Ok(false));
        keys.release().unwrap();
        assert!(heard.try_recv().is_err());
    }
}
