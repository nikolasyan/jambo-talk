//! O ícone perto do relógio. Fechar a janela só esconde o app: é por aqui que ele volta, ou
//! fecha de verdade.

use std::{
    sync::{mpsc::channel, Arc},
    thread::JoinHandle,
    time::Duration,
};

use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, PostThreadMessageW, TranslateMessage, MSG, WM_QUIT,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// Clicou no ícone ou em "Abrir o Jambo Talk".
    Open,
    Quit,
}

const OPEN: &str = "abrir";
const QUIT: &str = "sair";

const PATIENCE: Duration = Duration::from_secs(10);

/// O ícone na bandeja. Soltar tira ele de lá. Só pode haver um por vez no programa.
pub struct Tray {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Tray {
    /// `rgba` é o desenho, com `side` pontos de lado. `on_event` roda na thread do ícone. Se o
    /// Explorador do Windows reiniciar, o ícone volta sozinho.
    pub fn start(
        rgba: Vec<u8>,
        side: u32,
        on_event: impl Fn(TrayEvent) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let icon = Icon::from_rgba(rgba, side, side).map_err(|e| e.to_string())?;
        let (ready, started) = channel();
        let thread = std::thread::Builder::new()
            .name("bandeja".into())
            .spawn(move || {
                listen(on_event);
                // O ícone é da thread que o cria, e só responde enquanto ela lê a fila.
                let tray = build(icon);
                let id = tray.as_ref().map(|_| unsafe { GetCurrentThreadId() });
                let _ = ready.send(id.map_err(Clone::clone));
                let mut message = MSG::default();
                while tray.is_ok() && unsafe { GetMessageW(&mut message, None, 0, 0).0 } > 0 {
                    unsafe {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let thread_id = started
            .recv_timeout(PATIENCE)
            .map_err(|_| "o Windows não respondeu a tempo")??;
        Ok(Self {
            thread_id,
            thread: Some(thread),
        })
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(on_event: impl Fn(TrayEvent) + Send + Sync + 'static) {
    let on_event = Arc::new(on_event);
    let menu = on_event.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        match event.id.as_ref() {
            OPEN => menu(TrayEvent::Open),
            QUIT => menu(TrayEvent::Quit),
            _ => {}
        }
    })));
    TrayIconEvent::set_event_handler(Some(move |event| {
        let clicked = matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        );
        if clicked {
            on_event(TrayEvent::Open);
        }
    }));
}

fn build(icon: Icon) -> Result<TrayIcon, String> {
    let menu = Menu::with_items(&[
        &MenuItem::with_id(OPEN, "Abrir o Jambo Talk", true, None),
        &MenuItem::with_id(QUIT, "Sair", true, None),
    ])
    .map_err(|e| e.to_string())?;
    TrayIconBuilder::new()
        .with_tooltip("Jambo Talk")
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Põe um ícone de verdade perto do relógio por um instante.
    #[test]
    #[ignore = "aparece na tela"]
    fn o_icone_aparece_e_sai() {
        for _ in 0..2 {
            let red = [200, 30, 30, 255].repeat(32 * 32);
            let tray = Tray::start(red, 32, |_| {}).unwrap();
            std::thread::sleep(Duration::from_millis(500));
            drop(tray);
        }
    }

    #[test]
    fn desenho_com_medida_errada_nao_abre() {
        assert!(Tray::start(vec![0; 7], 32, |_| {}).is_err());
    }
}
