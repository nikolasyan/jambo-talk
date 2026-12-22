//! Ícone na bandeja do Windows, perto do relógio.
//!
//! Fechar a janela só esconde o app: ele continua online, na chamada e
//! recebendo a galera, como o Discord. Pra fechar de verdade, é o "Sair" do
//! menu da bandeja. Um clique no ícone abre a janela de novo.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, Window, WindowEvent,
};

const OPEN: &str = "abrir";
const QUIT: &str = "sair";

/// Evento com `true` quando a janela aparece e `false` quando some (bandeja ou
/// minimizada). O mesmo nome de `src/lib/api/events.ts`.
const WINDOW_SHOWN: &str = "window_shown";

static SHOWN: AtomicBool = AtomicBool::new(true);

/// Cria o ícone e o menu da bandeja.
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, OPEN, "Abrir o Jambo Talk", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Sair", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;

    let mut tray = TrayIconBuilder::with_id("principal")
        .tooltip("Jambo Talk")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            OPEN => show_main(app),
            QUIT => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Fechar a janela esconde em vez de sair.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            match window.hide() {
                Ok(()) => tell_shown(window.app_handle(), false),
                Err(err) => tracing::warn!("não consegui esconder a janela: {err}"),
            }
        }
        // Minimizar e restaurar chegam como mudança de tamanho.
        WindowEvent::Resized(_) => {
            let shown =
                window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false);
            tell_shown(window.app_handle(), shown);
        }
        _ => {}
    }
}

/// Conta pro front se a janela está à vista, só quando muda.
fn tell_shown(app: &AppHandle, shown: bool) {
    if SHOWN.swap(shown, Ordering::Relaxed) != shown {
        let _ = app.emit(WINDOW_SHOWN, shown);
    }
}

/// Mostra a janela principal e traz pra frente.
pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        tell_shown(app, true);
    }
}
