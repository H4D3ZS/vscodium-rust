//! Finding or installing `lemond`.
//!
//! The runtime is Lemonade's official *embeddable* build (a portable
//! zip/tarball published with every lemonade-sdk/lemonade release): no
//! installer, no admin rights, and a private instance that does not touch a
//! global Lemonade the user may also run. Downloading it needs the user's
//! consent, which the wizard asks for before calling [`install`].

use super::super::archive::{extract, find_file};
use super::super::download::{download, ProgressFn};
use super::super::hardware::HardwareProfile;
use super::super::llamacpp::release::{Asset, Release};
use super::super::paths;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const RELEASE_API: &str = "https://api.github.com/repos/lemonade-sdk/lemonade/releases/latest";
pub const LEMOND_BIN: &str = if cfg!(windows) { "lemond.exe" } else { "lemond" };

fn marker() -> PathBuf {
    paths::runtime_dir().join("lemonade-current.txt")
}

/// Release-asset suffix of the embeddable build for a platform.
pub fn embeddable_suffix(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64") => Some("macos-arm64.tar.gz"),
        ("linux", "x86_64") => Some("ubuntu-x64.tar.gz"),
        ("linux", "aarch64") => Some("ubuntu-arm64.tar.gz"),
        ("windows", "x86_64") => Some("windows-x64.zip"),
        _ => None,
    }
}

pub fn select_embeddable(release: &Release, os: &str, arch: &str) -> Option<Asset> {
    let sfx = embeddable_suffix(os, arch)?;
    release.assets.iter().find(|a| a.name.starts_with("lemonade-embeddable-") && a.name.ends_with(sfx)).cloned()
}

pub async fn latest_embeddable(hw: &HardwareProfile) -> Result<(String, Asset), String> {
    let release: Release = reqwest::Client::new()
        .get(RELEASE_API)
        .header("User-Agent", "vscodium-rust-local-ai")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("cannot reach the Lemonade releases: {e}"))?
        .json()
        .await
        .map_err(|e| format!("unexpected GitHub response: {e}"))?;
    select_embeddable(&release, &hw.os, &hw.arch)
        .map(|a| (release.tag_name.clone(), a))
        .ok_or_else(|| format!("Lemonade publishes no embeddable build for {}-{}", hw.os, hw.arch))
}

fn on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(LEMOND_BIN)).find(|p| p.is_file())
}

/// A usable `lemond`: `LEMOND_PATH`, our embeddable install, or `PATH`.
pub fn installed_lemond() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("LEMOND_PATH").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let ours = std::fs::read_to_string(marker()).ok().and_then(|d| find_file(Path::new(d.trim()), LEMOND_BIN));
    ours.or_else(on_path)
}

/// Download and unpack the embeddable build; returns the `lemond` path.
pub async fn install(hw: &HardwareProfile, on_progress: ProgressFn<'_>, cancel: &AtomicBool) -> Result<PathBuf, String> {
    let (tag, asset) = latest_embeddable(hw).await?;
    let dest = paths::runtime_dir().join(format!("lemonade-{tag}"));
    let archive = download(&asset, &paths::runtime_dir().join("downloads"), on_progress, cancel)
        .await
        .map_err(|e| e.to_string())?;
    let (src, to) = (archive.clone(), dest.clone());
    tokio::task::spawn_blocking(move || extract(&src, &to)).await.map_err(|e| e.to_string())??;
    let _ = std::fs::remove_file(archive);
    let exe = find_file(&dest, LEMOND_BIN).ok_or_else(|| format!("{LEMOND_BIN} not found in the Lemonade archive"))?;
    std::fs::write(marker(), dest.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release() -> Release {
        let names = [
            "Lemonade-2026.48.3-Darwin.pkg",
            "lemonade-2026.48.3.tar.gz",
            "lemonade-embeddable-2026.48.3-macos-arm64.tar.gz",
            "lemonade-embeddable-2026.48.3-ubuntu-x64.tar.gz",
            "lemonade-embeddable-2026.48.3-ubuntu-arm64.tar.gz",
            "lemonade-embeddable-2026.48.3-windows-x64.zip",
            "lemonade.msi",
        ];
        Release {
            tag_name: "v2026.48.3".into(),
            assets: names
                .iter()
                .map(|n| Asset { name: n.to_string(), url: format!("https://x/{n}"), size: 1, digest: Some("sha256:ab".into()) })
                .collect(),
        }
    }

    #[test]
    fn picks_the_embeddable_archive_per_platform() {
        let r = release();
        let name = |os, arch| select_embeddable(&r, os, arch).map(|a| a.name);
        assert_eq!(name("macos", "aarch64").as_deref(), Some("lemonade-embeddable-2026.48.3-macos-arm64.tar.gz"));
        assert_eq!(name("windows", "x86_64").as_deref(), Some("lemonade-embeddable-2026.48.3-windows-x64.zip"));
        assert_eq!(name("linux", "aarch64").as_deref(), Some("lemonade-embeddable-2026.48.3-ubuntu-arm64.tar.gz"));
        assert_eq!(name("macos", "x86_64"), None, "no Intel-Mac build is published");
    }
}
