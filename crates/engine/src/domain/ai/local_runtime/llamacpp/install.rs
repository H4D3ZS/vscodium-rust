//! Finding or installing `llama-server`.
//!
//! Lookup order: `LLAMA_SERVER_PATH`, a build we installed earlier, then
//! `PATH`. Installing downloads the official llama.cpp release archive for
//! this hardware (pinned tag and sha256 in `pins.rs`), extracts it under
//! `<data dir>/vscodium-rust/runtime/<tag>-<flavor>/` and records it.

use super::super::archive::{extract, find_file};
use super::super::download::{download, ModelSource, ProgressFn};
use super::super::hardware::HardwareProfile;
use super::super::paths;
use super::release;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub const SERVER_BIN: &str = if cfg!(windows) { "llama-server.exe" } else { "llama-server" };

fn current_marker() -> PathBuf {
    paths::runtime_dir().join("current.txt")
}

fn on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(SERVER_BIN)).find(|p| p.is_file())
}

/// A usable `llama-server`, if one is present.
pub fn installed_server() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("LLAMA_SERVER_PATH").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let ours = std::fs::read_to_string(current_marker())
        .ok()
        .and_then(|d| find_file(Path::new(d.trim()), SERVER_BIN));
    ours.or_else(on_path)
}

/// Download and extract the right build; returns the `llama-server` path.
pub async fn install(
    hw: &HardwareProfile,
    on_progress: ProgressFn<'_>,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let (tag, flavor, assets) = release::pinned_for(hw)?;
    let dest = paths::runtime_dir().join(format!("{tag}-{flavor:?}").to_lowercase());
    let archives = paths::runtime_dir().join("downloads");
    for asset in &assets {
        if asset.sha256().is_none() {
            return Err(format!("refusing to install {}: no pinned sha256", asset.name));
        }
        let file = download(asset, &archives, on_progress, cancel).await.map_err(|e| e.to_string())?;
        let (src, to) = (file.clone(), dest.clone());
        tokio::task::spawn_blocking(move || extract(&src, &to)).await.map_err(|e| e.to_string())??;
        let _ = std::fs::remove_file(file);
    }
    let server = find_file(&dest, SERVER_BIN).ok_or_else(|| format!("{SERVER_BIN} not found in the release archive"))?;
    std::fs::write(current_marker(), dest.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    Ok(server)
}
