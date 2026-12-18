//! App desktop do Jambo Talk.
//!
//! Esta camada é fina de propósito: ela liga o [`jambo_core::Node`] quando o
//! app abre, repassa os eventos do núcleo pro front e expõe os comandos de
//! [`commands`]. Regra de negócio fica no `jambo-core`.

mod commands;
mod state;

use std::path::PathBuf;

use jambo_core::{CoreEvent, Node, NodeConfig};
use tauri::{Emitter, Manager, RunEvent};
use tracing_subscriber::EnvFilter;

use crate::state::AppState;

/// Nomes dos eventos que o front escuta. Os mesmos de `src/lib/api/events.ts`.
pub mod event {
    pub const PRESENCE_UPDATED: &str = "presence_updated";
    pub const SIGNAL_RECEIVED: &str = "signal_received";
    pub const NET_STATUS: &str = "net_status";
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,jambo_core=debug")),
        )
        .init();

    let app = tauri::Builder::default()
        .manage(AppState::default())
        .setup(|app| {
            let data_dir = data_dir(app.handle())?;
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                start_node(handle, data_dir).await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::profile_get,
            commands::profile_save,
            commands::group_get,
            commands::presence_get,
            commands::net_status_get,
            commands::channel_join,
            commands::channel_leave,
            commands::media_state_set,
            commands::signal_send,
        ])
        .build(tauri::generate_context!())
        .expect("não consegui montar o app");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            if let Some(node) = handle.state::<AppState>().node() {
                tauri::async_runtime::block_on(node.shutdown());
            }
        }
    });
}

/// Pasta de dados do app. `JAMBO_DATA_DIR` troca a pasta, pra rodar dois
/// apps no mesmo PC durante os testes.
fn data_dir(handle: &tauri::AppHandle) -> tauri::Result<PathBuf> {
    match std::env::var_os("JAMBO_DATA_DIR") {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => handle.path().app_data_dir(),
    }
}

/// Liga o nó e fica repassando os eventos dele pro front.
async fn start_node(handle: tauri::AppHandle, data_dir: PathBuf) {
    let (node, mut events) = match Node::start(NodeConfig::new(data_dir)).await {
        Ok(started) => started,
        Err(err) => {
            tracing::error!("não consegui ligar a rede: {err}");
            handle.state::<AppState>().fail(err.to_string());
            return;
        }
    };
    handle.state::<AppState>().set_node(node);

    while let Some(event) = events.recv().await {
        let sent = match event {
            CoreEvent::Presence(members) => handle.emit(event::PRESENCE_UPDATED, members),
            CoreEvent::Signal(signal) => handle.emit(event::SIGNAL_RECEIVED, signal),
            CoreEvent::Net(status) => handle.emit(event::NET_STATUS, status),
        };
        if let Err(err) = sent {
            tracing::warn!("não consegui avisar o front: {err}");
        }
    }
}
