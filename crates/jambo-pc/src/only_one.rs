//! Um app só por PC: abrir de novo traz a janela do que já está aberto.
//!
//! Os nomes e a mensagem são os do Tauri, que a v0.1.3 usa: a versão antiga e a nova também
//! não abrem juntas, que seriam dois apps na mesma pasta de dados.

use std::{
    cell::RefCell,
    sync::mpsc::channel,
    thread::JoinHandle,
    time::{Duration, Instant},
};

use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{
            CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, HANDLE, HWND,
            LPARAM, LRESULT, WPARAM,
        },
        System::{
            DataExchange::COPYDATASTRUCT,
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateMutexW, GetCurrentThreadId},
        },
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow,
            DispatchMessageW, FindWindowExW, GetMessageW, GetWindowThreadProcessId,
            PostThreadMessageW, RegisterClassExW, SendMessageTimeoutW, HWND_MESSAGE, MSG,
            SMTO_ABORTIFHUNG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA, WM_QUIT, WNDCLASSEXW,
        },
    },
};

use crate::wide;

/// O que vai na mensagem: a pasta e os argumentos, separados por `|`. Todas as versões aceitam.
const AGAIN: usize = 1542;
/// O jeito novo do Tauri, separado por zero.
const AGAIN_NUL: usize = 1543;

/// Quanto o segundo app espera pela janela do primeiro, que pode estar abrindo agora.
const FIND: Duration = Duration::from_secs(1);
/// E quanto espera ele responder.
const ANSWER_MS: u32 = 5_000;

/// Enquanto existir, este é o app do PC. Soltar deixa outro abrir.
pub struct OnlyOne {
    _lock: Lock,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

struct Lock(HANDLE);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub enum Claim {
    /// Pode abrir.
    Mine(OnlyOne),
    /// Já há um aberto. `told` diz se ele respondeu e vai mostrar a janela.
    Taken { told: bool },
}

/// `id` é o identificador do app. `on_again` roda noutra thread cada vez que alguém tenta abrir
/// outro.
pub fn claim(id: &str, on_again: impl Fn() + Send + 'static) -> Result<Claim, String> {
    let (class, title) = (wide(&format!("{id}-sic")), wide(&format!("{id}-siw")));
    let name = wide(&format!("{id}-sim"));
    let (lock, error) = unsafe {
        let lock = CreateMutexW(None, false, PCWSTR(name.as_ptr()));
        (lock, GetLastError())
    };
    let lock = match lock {
        Ok(lock) => Lock(lock),
        // Um aberto como administrador.
        Err(_) if error == ERROR_ACCESS_DENIED => {
            let told = tell(&class, &title);
            return Ok(Claim::Taken { told });
        }
        Err(err) => return Err(err.message()),
    };
    if error == ERROR_ALREADY_EXISTS {
        drop(lock);
        let told = tell(&class, &title);
        return Ok(Claim::Taken { told });
    }
    let (ready, started) = channel();
    let thread = std::thread::Builder::new()
        .name("um-app-so".into())
        .spawn(move || {
            CALLBACK.set(Some(Box::new(on_again)));
            let window = unsafe { open_window(&class, &title) };
            let opened = window.as_ref().map(|_| unsafe { GetCurrentThreadId() });
            let _ = ready.send(opened.map_err(|e| e.message()));
            let Ok(window) = window else { return };
            let mut message = MSG::default();
            unsafe {
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    DispatchMessageW(&message);
                }
                let _ = DestroyWindow(window);
            }
        })
        .map_err(|e| e.to_string())?;
    let thread_id = started.recv().map_err(|e| e.to_string())??;
    Ok(Claim::Mine(OnlyOne {
        _lock: lock,
        thread_id,
        thread: Some(thread),
    }))
}

impl Drop for OnlyOne {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Pede ao app aberto que mostre a janela.
fn tell(class: &[u16], title: &[u16]) -> bool {
    let started = Instant::now();
    let (class, title) = (PCWSTR(class.as_ptr()), PCWSTR(title.as_ptr()));
    let window = loop {
        match unsafe { FindWindowExW(None, None, class, title) } {
            Ok(window) if !window.is_invalid() => break window,
            _ if started.elapsed() > FIND => return false,
            _ => std::thread::sleep(Duration::from_millis(25)),
        }
    };
    let text = "|";
    let data = COPYDATASTRUCT {
        dwData: AGAIN,
        cbData: text.len() as u32,
        lpData: text.as_ptr().cast_mut().cast(),
    };
    unsafe {
        // Só quem acabou de ser aberto pode trazer uma janela pra frente: passa a vez.
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        let _ = AllowSetForegroundWindow(process);
        let data = LPARAM(&raw const data as isize);
        SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            WPARAM(0),
            data,
            SMTO_ABORTIFHUNG,
            ANSWER_MS,
            None,
        )
        .0 != 0
    }
}

type Callback = Box<dyn Fn()>;

thread_local! {
    /// De quem é a janela desta thread.
    static CALLBACK: RefCell<Option<Callback>> = const { RefCell::new(None) };
}

unsafe fn open_window(class: &[u16], title: &[u16]) -> windows::core::Result<HWND> {
    let module = GetModuleHandleW(None)?.into();
    let class = PCWSTR(class.as_ptr());
    // Se a classe já existe, é nossa, de antes: a janela abre igual.
    RegisterClassExW(&WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(on_message),
        hInstance: module,
        lpszClassName: class,
        ..Default::default()
    });
    CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class,
        PCWSTR(title.as_ptr()),
        WINDOW_STYLE(0),
        0,
        0,
        0,
        0,
        Some(HWND_MESSAGE),
        None,
        Some(module),
        None,
    )
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    w: WPARAM,
    data: LPARAM,
) -> LRESULT {
    if message != WM_COPYDATA || data.0 == 0 {
        return DefWindowProcW(window, message, w, data);
    }
    // O que veio junto não interessa, e pode ser de qualquer programa.
    let kind = (*(data.0 as *const COPYDATASTRUCT)).dwData;
    if kind == AGAIN || kind == AGAIN_NUL {
        CALLBACK.with_borrow(|callback| {
            if let Some(callback) = callback {
                callback();
            }
        });
    }
    LRESULT(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_segundo_nao_abre_e_o_primeiro_fica_sabendo() {
        let id = format!("jambo-teste-{}", std::process::id());
        let (say, asked) = channel();
        let first = claim(&id, move || say.send(()).unwrap_or_default()).unwrap();
        let Claim::Mine(first) = first else {
            panic!("ninguém tinha aberto");
        };
        for _ in 0..2 {
            let second = claim(&id, || panic!("não é o dono")).unwrap();
            assert!(matches!(second, Claim::Taken { told: true }));
            asked.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        // Outro app não tem nada com isso.
        let other = claim(&format!("{id}-outro"), || {}).unwrap();
        assert!(matches!(other, Claim::Mine(_)));
        drop(first);
        assert!(matches!(claim(&id, || {}).unwrap(), Claim::Mine(_)));
    }
}
