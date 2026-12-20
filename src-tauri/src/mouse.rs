//! Botões laterais do mouse pro "apertar pra falar".
//!
//! O atalho global do Windows só aceita teclado. Pros botões laterais (Mouse
//! 4, o de trás, e Mouse 5, o da frente), o app instala um gancho de mouse de
//! baixo nível (`WH_MOUSE_LL`) numa thread própria. O gancho só olha: todo
//! clique segue pro app que está na frente, então o botão continua chegando no
//! jogo.
//!
//! O gancho é instalado na primeira vez que alguém escolhe um botão do mouse
//! e fica até o app fechar; enquanto nenhum botão está escolhido, ele ignora
//! tudo. Cada aperto e solta vira o evento `ptt_mouse` pro front. Se o
//! Windows recusar o gancho, o comando devolve o erro e a próxima escolha
//! tenta de novo.

use std::sync::{
    atomic::{AtomicU16, Ordering},
    mpsc, Mutex, OnceLock,
};

use tauri::{AppHandle, Emitter};

/// Nome do evento que o front escuta.
pub const EVENT: &str = "ptt_mouse";

/// Botão escolhido: 1 = Mouse 4 (XBUTTON1), 2 = Mouse 5 (XBUTTON2), 0 = nenhum.
static TARGET: AtomicU16 = AtomicU16::new(0);

/// Fila entre o gancho (que precisa responder rápido) e quem avisa o front.
static EVENTS: OnceLock<mpsc::Sender<bool>> = OnceLock::new();

/// Se o gancho já está de pé.
static HOOKED: Mutex<bool> = Mutex::new(false);

/// Começa a escutar um botão lateral (4 ou 5).
pub fn start(app: &AppHandle, button: u8) -> Result<(), String> {
    let target = match button {
        4 => 1,
        5 => 2,
        _ => return Err(format!("o botão {button} do mouse não é lateral")),
    };
    install(app)?;
    TARGET.store(target, Ordering::Relaxed);
    Ok(())
}

/// Para de escutar.
pub fn stop() {
    TARGET.store(0, Ordering::Relaxed);
}

/// Instala o gancho uma vez só. Volta quando o Windows aceitou ou recusou.
fn install(app: &AppHandle) -> Result<(), String> {
    let mut hooked = HOOKED.lock().unwrap();
    if *hooked {
        return Ok(());
    }
    if EVENTS.get().is_none() {
        let (tx, rx) = mpsc::channel::<bool>();
        // Quem avisa o front fica fora do gancho, pra ele nunca atrasar o mouse.
        let handle = app.clone();
        std::thread::Builder::new()
            .name("ptt-mouse-avisos".into())
            .spawn(move || {
                for down in rx {
                    let _ = handle.emit(EVENT, down);
                }
            })
            .map_err(|e| e.to_string())?;
        let _ = EVENTS.set(tx);
    }
    hook::spawn()?;
    *hooked = true;
    Ok(())
}

#[cfg(windows)]
mod hook {
    use std::sync::{atomic::Ordering, mpsc};

    use windows_sys::Win32::{
        Foundation::{LPARAM, LRESULT, WPARAM},
        UI::WindowsAndMessaging::{
            CallNextHookEx, GetMessageW, SetWindowsHookExW, MSG, MSLLHOOKSTRUCT, WH_MOUSE_LL,
            WM_XBUTTONDOWN, WM_XBUTTONUP,
        },
    };

    use super::{EVENTS, TARGET};

    /// Liga o gancho numa thread que fica no laço de mensagens do Windows,
    /// que é o que mantém um gancho de baixo nível funcionando. Espera a
    /// resposta do Windows, que sai na hora.
    pub fn spawn() -> Result<(), String> {
        let (answer, result) = mpsc::channel();
        std::thread::Builder::new()
            .name("ptt-mouse-gancho".into())
            .spawn(move || unsafe {
                let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), std::ptr::null_mut(), 0);
                if hook.is_null() {
                    let err = std::io::Error::last_os_error();
                    tracing::warn!("não consegui escutar os botões do mouse: {err}");
                    let _ = answer.send(Err(format!(
                        "o Windows não deixou escutar os botões do mouse: {err}"
                    )));
                    return;
                }
                let _ = answer.send(Ok(()));
                tracing::info!("escutando os botões laterais do mouse");
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
            })
            .map_err(|e| e.to_string())?;
        result.recv().map_err(|e| e.to_string())?
    }

    unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            let message = wparam as u32;
            if message == WM_XBUTTONDOWN || message == WM_XBUTTONUP {
                let info = &*(lparam as *const MSLLHOOKSTRUCT);
                // A parte de cima de `mouseData` diz qual botão lateral foi.
                let button = (info.mouseData >> 16) as u16;
                let target = TARGET.load(Ordering::Relaxed);
                if target != 0 && button == target {
                    if let Some(tx) = EVENTS.get() {
                        let _ = tx.send(message == WM_XBUTTONDOWN);
                    }
                }
            }
        }
        // Sempre repassa: o clique continua chegando no jogo.
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }
}

#[cfg(not(windows))]
mod hook {
    pub fn spawn() -> Result<(), String> {
        Err("botão do mouse pra falar só funciona no Windows".into())
    }
}
