//! Ícone na bandeja do Windows, perto do relógio.
//!
//! Fechar a janela só esconde o app: ele continua online, na chamada e
//! recebendo a galera, como o Discord. Pra fechar de verdade, é o "Sair" do
//! menu da bandeja. Um clique no ícone abre a janela de novo.

use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Window, WindowEvent,
};

const OPEN: &str = "abrir";
const QUIT: &str = "sair";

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
    if let WindowEvent::CloseRequested { api, .. } = event {
        api.prevent_close();
        if let Err(err) = window.hide() {
            tracing::warn!("não consegui esconder a janela: {err}");
        }
    }
}

/// Mostra a janela principal e traz pra frente.
pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}
