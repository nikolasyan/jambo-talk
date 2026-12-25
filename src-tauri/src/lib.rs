//! App desktop do Jambo Talk.
//!
//! Esta camada é fina de propósito: ela liga o [`jambo_core::Node`] quando o
//! app abre, repassa os eventos do núcleo pro front e expõe os comandos de
//! [`commands`]. Regra de negócio fica no `jambo-core`.

mod commands;
mod devices;
mod diagnostics;
mod logs;
mod metrics;
mod mixer;
mod mouse;
mod problems;
mod processes;
mod screen_sound;
mod sound;
mod state;
mod tray;

use std::{path::PathBuf, time::Duration};

use jambo_core::{CoreEvent, Node, NodeConfig, Problem};
use tauri::{Emitter, Manager, RunEvent};

use crate::state::AppState;

/// Nomes dos eventos que o front escuta. Os mesmos de `src/lib/api/events.ts`.
pub mod event {
    pub const PRESENCE_UPDATED: &str = "presence_updated";
    pub const SIGNAL_RECEIVED: &str = "signal_received";
    pub const NET_STATUS: &str = "net_status";
    pub const NET_REPORT: &str = "net_report";
    pub const GROUP_UPDATED: &str = "group_updated";
}

pub fn run() {
    let mut builder = tauri::Builder::default();
    // Um app só por PC: abrir de novo (pelo atalho, por exemplo) só traz a
    // janela que já está na bandeja. Com `JAMBO_DATA_DIR`, nos testes com
    // dois apps no mesmo PC, a trava fica desligada.
    if std::env::var_os("JAMBO_DATA_DIR").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main(app);
        }));
    }
    let app = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        // Atalho global do "apertar pra falar", que vale com o jogo na frente.
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState::default())
        .manage(problems::Problems::default())
        // A página de antes não existe mais, então ninguém pararia a captura dela.
        .on_page_load(|_, page| {
            if page.event() == tauri::webview::PageLoadEvent::Started {
                screen_sound::stop_all();
            }
        })
        .setup(|app| {
            let data_dir = data_dir(app.handle())?;
            // O log liga aqui porque a pasta de dados só existe depois do setup.
            let logs = logs::dir(&data_dir);
            let guard = logs::init(&data_dir);
            if problems::crashed_last_time(&logs) {
                problems::tell(app.handle(), Problem::Crashed);
            }
            problems::keep_crashes(logs.clone());
            match guard {
                Some(guard) => {
                    app.manage(guard);
                }
                None => problems::tell(app.handle(), Problem::NoLog),
            }
            tracing::info!(
                versao = env!("CARGO_PKG_VERSION"),
                pasta = %data_dir.display(),
                "Jambo Talk abrindo"
            );
            tray::install(app.handle())?;
            app.manage(metrics::Metrics::new(&logs));
            mixer::spawn();
            let front = app.handle().clone();
            let blind = front.clone();
            devices::watch(
                move || {
                    let _ = front.emit(devices::DEFAULT_MIC_CHANGED, ());
                },
                move || problems::tell(&blind, Problem::MicWatch),
            );
            app.resources_table().add(Goodbye(app.handle().clone()));
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                start_node(handle, data_dir).await;
            });
            Ok(())
        })
        .on_window_event(tray::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::profile_get,
            commands::profile_save,
            commands::group_code_set,
            commands::group_get,
            commands::presence_get,
            commands::net_status_get,
            commands::net_report_get,
            commands::net_recheck,
            commands::channel_create,
            commands::channel_rename,
            commands::channel_delete,
            commands::group_rename,
            commands::channel_join,
            commands::channel_leave,
            commands::media_state_set,
            commands::signal_send,
            commands::sound_play,
            commands::log_write,
            commands::problems_take,
            commands::logs_open,
            commands::metrics_write,
            commands::app_usage,
            commands::diagnostics_export,
            commands::window_has_app_sound,
            commands::screen_sound_start,
            commands::screen_sound_stop,
            commands::windows_settings_open,
            commands::ptt_mouse_start,
            commands::ptt_mouse_stop,
        ])
        .build(tauri::generate_context!())
        .expect("não consegui montar o app");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            tracing::info!("Jambo Talk fechando");
            say_goodbye(handle);
        }
    });
}

/// Avisa o grupo e fecha a rede. Depois da primeira vez não faz mais nada.
fn say_goodbye(handle: &tauri::AppHandle) {
    if let Some(node) = handle.state::<AppState>().node() {
        tauri::async_runtime::block_on(node.shutdown());
    }
}

/// A despedida de quem fecha sem passar pelo `RunEvent::Exit`.
///
/// No Windows, instalar uma atualização abre o instalador e encerra o
/// processo na hora. A única chance antes disso é a limpeza do Tauri
/// (`cleanup_before_exit`), que solta tudo o que está na tabela de recursos.
struct Goodbye(tauri::AppHandle);

impl tauri::Resource for Goodbye {}

impl Drop for Goodbye {
    fn drop(&mut self) {
        let handle = self.0.clone();
        // A limpeza roda dentro do tokio, que não deixa esperar ali mesmo.
        let _ = std::thread::spawn(move || say_goodbye(&handle)).join();
    }
}

/// Pasta de dados do app. `JAMBO_DATA_DIR` troca a pasta, pra rodar dois
/// apps no mesmo PC durante os testes.
pub(crate) fn data_dir(handle: &tauri::AppHandle) -> tauri::Result<PathBuf> {
    match std::env::var_os("JAMBO_DATA_DIR") {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => handle.path().app_data_dir(),
    }
}

/// Quantas vezes tentar ligar o nó, e a pausa entre elas. A tela espera por até
/// 15 segundos (`AppState::ready`), então tudo precisa caber nisso.
const START_TRIES: u32 = 3;
const START_PAUSE: Duration = Duration::from_secs(3);

/// Liga o nó e fica repassando os eventos dele pro front.
async fn start_node(handle: tauri::AppHandle, data_dir: PathBuf) {
    let mut tries = 1;
    let (node, mut events) = loop {
        match Node::start(NodeConfig::new(&data_dir)).await {
            Ok(started) => break started,
            Err(err) if tries < START_TRIES => {
                tracing::warn!("não consegui ligar, tentando de novo: {err}");
                tries += 1;
                tokio::time::sleep(START_PAUSE).await;
            }
            Err(err) => {
                tracing::error!("não consegui ligar: {err}");
                handle.state::<AppState>().fail(err.to_string());
                return;
            }
        }
    };
    handle.state::<AppState>().set_node(node);

    while let Some(event) = events.recv().await {
        let sent = match event {
            CoreEvent::Presence(members) => handle.emit(event::PRESENCE_UPDATED, members),
            CoreEvent::Signal(signal) => handle.emit(event::SIGNAL_RECEIVED, signal),
            CoreEvent::Net(status) => handle.emit(event::NET_STATUS, status),
            CoreEvent::Report(report) => handle.emit(event::NET_REPORT, report),
            CoreEvent::Group(group) => handle.emit(event::GROUP_UPDATED, group),
            // O front antigo toca sempre os sons do app.
            CoreEvent::Sounds(_) => Ok(()),
            CoreEvent::Problem(problem) => {
                problems::tell(&handle, problem);
                Ok(())
            }
        };
        if let Err(err) = sent {
            tracing::warn!("não consegui avisar o front: {err}");
        }
    }
}
