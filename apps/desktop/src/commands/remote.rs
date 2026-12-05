//! Phone remote: Settings → Remote, and the main window's side of the relay (see `crate::remote`).

use downlink_core::AppError;
use serde_json::Value;
use tauri::State;

use super::CmdResult;
use crate::remote::firewall::{self, FirewallStatus};
use crate::remote::{Remote, RemoteStatus};
use crate::state::AppState;

fn local(message: String) -> AppError {
    AppError::local(message)
}

#[tauri::command]
pub async fn remote_status(
    state: State<'_, AppState>,
    remote: State<'_, Remote>,
) -> CmdResult<RemoteStatus> {
    let svc = state.svc().await?;
    Ok(remote.status(&svc).await)
}

#[tauri::command]
pub async fn remote_set_enabled(
    state: State<'_, AppState>,
    remote: State<'_, Remote>,
    enabled: bool,
) -> CmdResult<RemoteStatus> {
    let svc = state.svc().await?;
    remote.set_enabled(&svc, enabled).await.map_err(local)?;
    Ok(remote.status(&svc).await)
}

#[tauri::command]
pub async fn remote_set_port(
    state: State<'_, AppState>,
    remote: State<'_, Remote>,
    port: u16,
) -> CmdResult<RemoteStatus> {
    let svc = state.svc().await?;
    remote.set_port(&svc, port).await.map_err(local)?;
    Ok(remote.status(&svc).await)
}

#[tauri::command]
pub async fn remote_new_code(
    state: State<'_, AppState>,
    remote: State<'_, Remote>,
) -> CmdResult<RemoteStatus> {
    let svc = state.svc().await?;
    remote.new_code();
    Ok(remote.status(&svc).await)
}

#[tauri::command]
pub async fn remote_remove_device(
    state: State<'_, AppState>,
    remote: State<'_, Remote>,
    id: String,
) -> CmdResult<RemoteStatus> {
    let svc = state.svc().await?;
    remote.remove_device(&id).await.map_err(local)?;
    Ok(remote.status(&svc).await)
}

#[tauri::command]
pub async fn remote_firewall_status(
    state: State<'_, AppState>,
    remote: State<'_, Remote>,
) -> CmdResult<FirewallStatus> {
    let svc = state.svc().await?;
    Ok(firewall::status(remote.port(&svc).await).await)
}

/// Shows the system's admin prompt, then reports the firewall again.
#[tauri::command]
pub async fn remote_fix_firewall(
    state: State<'_, AppState>,
    remote: State<'_, Remote>,
) -> CmdResult<FirewallStatus> {
    let svc = state.svc().await?;
    let port = remote.port(&svc).await;
    firewall::fix(port).await.map_err(local)?;
    Ok(firewall::status(port).await)
}

/// The main window answers a phone (`conn`) or tells every phone (`conn` null).
#[tauri::command]
pub fn remote_send(remote: State<'_, Remote>, conn: Option<u64>, msg: Value) {
    remote.send(conn, &msg);
}
