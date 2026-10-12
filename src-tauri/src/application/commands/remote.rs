//! Remote SSH workspace — thin adapters over `domain::workspace::remote_ssh`.

use crate::domain::workspace::remote_ssh as rssh;

#[tauri::command]
pub async fn remote_ssh_probe(
    host: String,
    user: String,
    port: Option<u16>,
) -> Result<serde_json::Value, String> {
    rssh::probe(host, user, port).await
}

#[tauri::command]
pub async fn remote_ssh_list_dir(
    host: String,
    user: String,
    remote_path: String,
    port: Option<u16>,
) -> Result<serde_json::Value, String> {
    rssh::list_dir(host, user, remote_path, port).await
}

#[tauri::command]
pub async fn remote_ssh_mount(
    state: tauri::State<'_, std::sync::Arc<crate::EditorState>>,
    host: String,
    user: String,
    remote_path: String,
    port: Option<u16>,
) -> Result<serde_json::Value, String> {
    let config_dir = state.config_dir.clone();
    rssh::mount(&config_dir, host, user, remote_path, port).await
}

#[tauri::command]
pub async fn remote_ssh_sync_pull() -> Result<serde_json::Value, String> {
    rssh::pull().await
}

#[tauri::command]
pub async fn remote_ssh_sync_push() -> Result<serde_json::Value, String> {
    rssh::push().await
}

#[tauri::command]
pub async fn remote_ssh_disconnect() -> Result<(), String> {
    rssh::disconnect().await
}

#[tauri::command]
pub async fn remote_ssh_status() -> Result<serde_json::Value, String> {
    rssh::status().await
}

#[tauri::command]
pub async fn remote_ssh_exec(
    command: String,
    cwd: Option<String>,
) -> Result<serde_json::Value, String> {
    rssh::exec(command, cwd).await
}

#[tauri::command]
pub async fn remote_ssh_read_file(remote_file: String) -> Result<String, String> {
    rssh::read_file(remote_file).await
}

#[tauri::command]
pub async fn remote_ssh_write_file(remote_file: String, content: String) -> Result<(), String> {
    rssh::write_file(remote_file, content).await
}

pub use rssh::{active_session, RemoteSession};
