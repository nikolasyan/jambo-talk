//! Comandos que o front chama com `invoke`.
//!
//! Cada comando aqui tem uma função de mesmo nome em `src/lib/api/commands.ts`.
//! Erros voltam como texto, já prontos pra mostrar na tela.

use jambo_core::{
    config, GroupInfo, GroupView, MemberView, NetReport, NetStatus, Problem, ProfileView,
};
use tauri::{Manager, State};

use crate::{problems::Problems, processes::WindowSound, state::AppState};

type Reply<T> = Result<T, String>;

/// O que falhou neste PC desde a última vez que a página perguntou.
#[tauri::command]
pub fn problems_take(problems: State<'_, Problems>) -> Vec<Problem> {
    problems.take()
}

/// O próprio perfil. `name` vem vazio antes da tela de entrada.
#[tauri::command]
pub async fn profile_get(state: State<'_, AppState>) -> Reply<ProfileView> {
    Ok(state.ready().await?.profile())
}

/// Salva nome e foto.
#[tauri::command]
pub async fn profile_save(
    state: State<'_, AppState>,
    name: String,
    avatar: Option<String>,
) -> Reply<ProfileView> {
    let node = state.ready().await?;
    node.save_profile(name, avatar)
        .await
        .map_err(|e| e.to_string())
}

/// Guarda o código do grupo digitado e entra no grupo. Trocar de código
/// troca de grupo.
#[tauri::command]
pub async fn group_code_set(state: State<'_, AppState>, code: String) -> Reply<ProfileView> {
    let node = state.ready().await?;
    node.set_group_code(code).await.map_err(|e| e.to_string())
}

/// Nome do grupo, canais e servidores STUN. Depois nome e canais chegam
/// pelo evento `group_updated`.
#[tauri::command]
pub async fn group_get(state: State<'_, AppState>) -> Reply<GroupInfo> {
    let group = state.ready().await?.group();
    Ok(GroupInfo {
        name: group.name,
        channels: group.channels,
        stun_servers: config::STUN_SERVERS.iter().map(|s| s.to_string()).collect(),
    })
}

/// Cria um canal de voz. Devolve o id.
#[tauri::command]
pub async fn channel_create(state: State<'_, AppState>, name: String) -> Reply<String> {
    let node = state.ready().await?;
    node.create_channel(name).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn channel_rename(state: State<'_, AppState>, id: String, name: String) -> Reply<()> {
    let node = state.ready().await?;
    node.rename_channel(id, name)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn channel_delete(state: State<'_, AppState>, id: String) -> Reply<()> {
    let node = state.ready().await?;
    node.delete_channel(id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn group_rename(state: State<'_, AppState>, name: String) -> Reply<GroupView> {
    let node = state.ready().await?;
    node.rename_group(name).await.map_err(|e| e.to_string())?;
    Ok(node.group())
}

/// A lista de membros agora. Depois ela chega pelo evento `presence_updated`.
#[tauri::command]
pub async fn presence_get(state: State<'_, AppState>) -> Reply<Vec<MemberView>> {
    Ok(state.ready().await?.members())
}

/// O estado da conexão agora. Depois ele chega pelo evento `net_status`.
#[tauri::command]
pub async fn net_status_get(state: State<'_, AppState>) -> Reply<NetStatus> {
    Ok(state.ready().await?.status())
}

/// O diagnóstico da conexão agora. Depois ele chega pelo evento `net_report`.
#[tauri::command]
pub async fn net_report_get(state: State<'_, AppState>) -> Reply<NetReport> {
    Ok(state.ready().await?.report())
}

/// Refaz os testes de conexão e tenta reconectar na hora.
#[tauri::command]
pub async fn net_recheck(state: State<'_, AppState>) -> Reply<()> {
    state.ready().await?.recheck();
    Ok(())
}

/// Entra num canal de voz, pelo id.
#[tauri::command]
pub async fn channel_join(state: State<'_, AppState>, channel: String) -> Reply<()> {
    let node = state.ready().await?;
    node.join_channel(channel).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn channel_leave(state: State<'_, AppState>) -> Reply<()> {
    state.ready().await?.leave_channel().await;
    Ok(())
}

#[tauri::command]
pub async fn media_state_set(
    state: State<'_, AppState>,
    mic: bool,
    cam: bool,
    screen: bool,
) -> Reply<()> {
    state.ready().await?.set_media(mic, cam, screen).await;
    Ok(())
}

/// Toca um dos sons de `sound.rs` e volta quando acaba. `speaker` é o nome da
/// saída de som escolhida; sem ela, vai na padrão. Devolve se o som saiu mesmo.
#[tauri::command]
pub async fn sound_play(which: String, speaker: Option<String>) -> Reply<bool> {
    tauri::async_runtime::spawn_blocking(move || crate::sound::play(&which, speaker.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}

/// Grava no log do app um aviso ou erro que veio do front.
#[tauri::command]
pub fn log_write(level: String, message: String) {
    // Mensagem gigante (um SDP inteiro, por exemplo) só ocupa espaço.
    let message: String = message.chars().take(4000).collect();
    match level.as_str() {
        "error" => tracing::error!(target: "front", "{message}"),
        "warn" => tracing::warn!(target: "front", "{message}"),
        _ => tracing::info!(target: "front", "{message}"),
    }
}

/// Começa a escutar um botão lateral do mouse (4 ou 5) pro apertar pra falar.
/// Cada aperto e solta chega no evento `ptt_mouse`.
#[tauri::command]
pub fn ptt_mouse_start(app: tauri::AppHandle, button: u8) -> Reply<()> {
    crate::mouse::start(&app, button)
}

/// Para de escutar o botão do mouse.
#[tauri::command]
pub fn ptt_mouse_stop() {
    crate::mouse::stop();
}

/// Abre a pasta dos logs no Explorador de Arquivos.
#[tauri::command]
pub fn logs_open(app: tauri::AppHandle) -> Reply<()> {
    let data_dir = crate::data_dir(&app).map_err(|e| e.to_string())?;
    let dir = crate::logs::dir(&data_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::process::Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map_err(|e| format!("não consegui abrir a pasta dos logs: {e}"))?;
    Ok(())
}

/// Grava os números da chamada no registro de desempenho deste PC.
#[tauri::command]
pub async fn metrics_write(
    app: tauri::AppHandle,
    line: serde_json::Map<String, serde_json::Value>,
) -> Reply<()> {
    // Olha todos os processos do PC: fora da thread da tela.
    tauri::async_runtime::spawn_blocking(move || app.state::<crate::metrics::Metrics>().write(line))
        .await
        .map_err(|e| e.to_string())?
}

/// CPU e memória do app agora, pros detalhes de Conexões.
#[tauri::command]
pub async fn app_usage(app: tauri::AppHandle) -> Reply<crate::metrics::AppUsage> {
    tauri::async_runtime::spawn_blocking(move || app.state::<crate::metrics::Metrics>().look())
        .await
        .map_err(|e| e.to_string())
}

/// Junta logs, registro de desempenho e um resumo num `.zip` em Downloads, sem
/// IPs nem o código do grupo, e mostra ele no Explorador. `details` é a parte do
/// resumo que só o front sabe. Devolve o nome do arquivo.
#[tauri::command]
pub async fn diagnostics_export(app: tauri::AppHandle, details: String) -> Reply<String> {
    let failed = |e: &dyn std::fmt::Display| format!("Não consegui montar o arquivo: {e}");
    let logs = crate::logs::dir(&crate::data_dir(&app).map_err(|e| failed(&e))?);
    let dest = app.path().download_dir().map_err(|e| failed(&e))?;
    // Funciona até com a rede sem ligar, que é um dos casos de querer o arquivo.
    let code = app
        .state::<AppState>()
        .node()
        .and_then(|node| node.profile().group_code)
        .unwrap_or_default();
    let summary = format!(
        "Jambo Talk {}\nWindows {}\nWebView2 {}\n\n{details}\n",
        env!("CARGO_PKG_VERSION"),
        windows_text(),
        tauri::webview_version().unwrap_or_else(|_| "?".into()),
    );
    let path = tauri::async_runtime::spawn_blocking(move || {
        crate::diagnostics::export(&logs, &dest, &summary, &[&code])
    })
    .await
    .map_err(|e| failed(&e))?
    .map_err(|e| failed(&e))?;

    // O arquivo já existe: sem o Explorador, a tela ainda diz onde ele está.
    if let Err(err) = reveal(&path) {
        tracing::warn!("não consegui mostrar o diagnóstico: {err}");
    }
    Ok(path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned())
}

#[cfg(windows)]
fn windows_text() -> String {
    let v = windows_version::OsVersion::current();
    format!("{}.{}.{}", v.major, v.minor, v.build)
}

#[cfg(not(windows))]
fn windows_text() -> String {
    "não".into()
}

/// Abre a pasta com o arquivo já marcado.
#[cfg(windows)]
fn reveal(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // O `explorer` quer as aspas só em volta do caminho, e não do argumento todo.
    std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(|_| ())
}

#[cfg(not(windows))]
fn reveal(_path: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}

/// O som dessa janela levaria a voz da galera junto? `window` é o número dela no
/// Windows.
#[tauri::command]
pub async fn window_has_app_sound(window: i64) -> Reply<bool> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::processes::sound_of_window(window as isize) == Some(WindowSound::App)
    })
    .await
    .map_err(|e| e.to_string())
}

/// Liga a captura do som da tela e volta quando ela abriu. `id` é um número da página,
/// pra desligar a captura certa. `window` é o número da janela no Windows; sem ele, vai o
/// som do PC inteiro menos o do app. O som chega em `sound`, no formato do `jambo-media`.
#[tauri::command]
pub async fn screen_sound_start(
    id: u64,
    window: Option<i64>,
    sound: tauri::ipc::Channel<tauri::ipc::Response>,
) -> Reply<()> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::screen_sound::start(id, window.map(|w| w as isize), sound)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Desliga a captura `id` do som da tela.
#[tauri::command]
pub async fn screen_sound_stop(id: u64) -> Reply<()> {
    tauri::async_runtime::spawn_blocking(move || crate::screen_sound::stop(id))
        .await
        .map_err(|e| e.to_string())
}

/// Abre uma página das Configurações do Windows. Só as desta lista.
#[tauri::command]
pub fn windows_settings_open(page: String) -> Reply<()> {
    let uri = match page.as_str() {
        "relogio" => "ms-settings:dateandtime",
        "microfone" => "ms-settings:privacy-microphone",
        _ => return Err("página desconhecida".into()),
    };
    std::process::Command::new("explorer")
        .arg(uri)
        .spawn()
        .map_err(|e| format!("não consegui abrir as Configurações: {e}"))?;
    Ok(())
}

/// Manda uma mensagem do WebRTC (oferta, resposta ou candidato) pra um membro.
#[tauri::command]
pub async fn signal_send(state: State<'_, AppState>, to: String, payload: String) -> Reply<()> {
    let node = state.ready().await?;
    node.send_signal(&to, payload)
        .await
        .map_err(|e| e.to_string())
}
