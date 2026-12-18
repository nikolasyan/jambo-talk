//! Comandos que o front chama com `invoke`.
//!
//! Cada comando aqui tem uma função de mesmo nome em `src/lib/api/commands.ts`.
//! Erros voltam como texto, já prontos pra mostrar na tela.

use jambo_core::{config, GroupInfo, MemberView, NetStatus, ProfileView};
use tauri::State;

use crate::state::AppState;

type Reply<T> = Result<T, String>;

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

/// Nome do grupo, canais e servidores STUN.
#[tauri::command]
pub fn group_get() -> GroupInfo {
    GroupInfo {
        name: config::group_name().to_owned(),
        channels: config::CHANNELS.iter().map(|c| c.to_string()).collect(),
        stun_servers: config::STUN_SERVERS.iter().map(|s| s.to_string()).collect(),
    }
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

/// Manda uma mensagem do WebRTC (oferta, resposta ou candidato) pra um membro.
#[tauri::command]
pub async fn signal_send(state: State<'_, AppState>, to: String, payload: String) -> Reply<()> {
    let node = state.ready().await?;
    node.send_signal(&to, payload)
        .await
        .map_err(|e| e.to_string())
}
