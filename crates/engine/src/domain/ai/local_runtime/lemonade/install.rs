//! Finding or installing `lemond`.
//!
//! The runtime is Lemonade's official *embeddable* build (a portable
//! zip/tarball published with every lemonade-sdk/lemonade release): no
//! installer, no admin rights, and a private instance that does not touch a
//! global Lemonade the user may also run. Downloading it needs the user's
//! consent, which the wizard asks for before calling [`install`]. The version
//! and sha256 are pinned in source (`pins.rs`); nothing is taken from a
//! "latest" API response.

use super::super::archive::{extract, find_file};
use super::super::download::{download, ModelSource, ProgressFn};
use super::super::hardware::HardwareProfile;
use super::super::llamacpp::release::Asset;
use super::super::paths;
use super::pins::{self, pinned_asset};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub const LEMOND_BIN: &str = if cfg!(windows) {
    "lemond.exe"
} else {
    "lemond"
};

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

/// The pinned build for this machine. No network: version and sha256 are in
/// source (`pins.rs`), so a compromised "latest" release cannot change them.
pub fn pinned_embeddable(hw: &HardwareProfile) -> Result<(String, Asset), String> {
    embeddable_suffix(&hw.os, &hw.arch)
        .and_then(pinned_asset)
        .map(|a| (pins::TAG.to_string(), a))
        .ok_or_else(|| {
            format!(
                "Lemonade publishes no embeddable build for {}-{}",
                hw.os, hw.arch
            )
        })
}

fn on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(LEMOND_BIN))
        .find(|p| p.is_file())
}

/// A usable `lemond`: `LEMOND_PATH`, our embeddable install, or `PATH`.
pub fn installed_lemond() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("LEMOND_PATH")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        return Some(p);
    }
    let ours = std::fs::read_to_string(marker())
        .ok()
        .and_then(|d| find_file(Path::new(d.trim()), LEMOND_BIN));
    ours.or_else(on_path)
}

/// Download the pinned build, verify its sha256, unpack; returns the `lemond` path.
pub async fn install(
    hw: &HardwareProfile,
    on_progress: ProgressFn<'_>,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let (tag, asset) = pinned_embeddable(hw)?;
    install_asset(&tag, &asset, &paths::runtime_dir(), on_progress, cancel).await
}

/// `install` for an explicit asset and runtime dir. The asset MUST carry a
/// digest: an unverifiable archive is refused before any byte is fetched.
pub async fn install_asset(
    tag: &str,
    asset: &Asset,
    runtime_dir: &Path,
    on_progress: ProgressFn<'_>,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    if asset.sha256().is_none() {
        return Err(format!(
            "refusing to install {}: no pinned sha256",
            asset.name
        ));
    }
    let dest = runtime_dir.join(format!("lemonade-{tag}"));
    let archive = download(asset, &runtime_dir.join("downloads"), on_progress, cancel)
        .await
        .map_err(|e| e.to_string())?;
    let (src, to) = (archive.clone(), dest.clone());
    tokio::task::spawn_blocking(move || extract(&src, &to))
        .await
        .map_err(|e| e.to_string())??;
    let _ = std::fs::remove_file(archive);
    let exe = find_file(&dest, LEMOND_BIN)
        .ok_or_else(|| format!("{LEMOND_BIN} not found in the Lemonade archive"))?;
    std::fs::write(
        runtime_dir.join("lemonade-current.txt"),
        dest.to_string_lossy().as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::Ordering;

    fn hw(os: &str, arch: &str) -> HardwareProfile {
        HardwareProfile {
            os: os.into(),
            arch: arch.into(),
            cpu_cores: 8,
            total_ram_mb: 16000,
            free_ram_mb: 8000,
            gpus: vec![],
            npu: None,
        }
    }

    #[test]
    fn pins_the_embeddable_archive_per_platform() {
        let name = |os, arch| pinned_embeddable(&hw(os, arch)).map(|(t, a)| (t, a.name));
        let (tag, n) = name("macos", "aarch64").unwrap();
        assert_eq!(
            (tag.as_str(), n.as_str()),
            (
                "v2026.48.3",
                "lemonade-embeddable-2026.48.3-macos-arm64.tar.gz"
            )
        );
        assert!(name("windows", "x86_64")
            .unwrap()
            .1
            .ends_with("windows-x64.zip"));
        assert!(
            name("macos", "x86_64").is_err(),
            "no Intel-Mac build is published"
        );
    }

    /// A valid `.tar.gz` containing a `lemond` file.
    fn lemonade_tarball() -> Vec<u8> {
        let mut tar = tar::Builder::new(Vec::new());
        let body = b"#!/bin/sh\n";
        let mut h = tar::Header::new_gnu();
        h.set_size(body.len() as u64);
        h.set_mode(0o755);
        h.set_cksum();
        tar.append_data(&mut h, "lemonade/lemond", &body[..])
            .unwrap();
        let raw = tar.into_inner().unwrap();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&raw).unwrap();
        gz.finish().unwrap()
    }

    /// Fake release server: serves `bytes` for any request.
    async fn serve(bytes: Vec<u8>) -> String {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut s, _)) = l.accept().await {
                let b = bytes.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let _ = s.read(&mut buf).await;
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        b.len()
                    );
                    let _ = s.write_all(head.as_bytes()).await;
                    let _ = s.write_all(&b).await;
                });
            }
        });
        format!("http://{addr}/lemonade-embeddable-9.9.9-ubuntu-x64.tar.gz")
    }

    fn asset(url: String, digest: Option<String>, size: u64) -> Asset {
        Asset {
            name: "lemonade-embeddable-9.9.9-ubuntu-x64.tar.gz".into(),
            url,
            size,
            digest,
        }
    }

    #[tokio::test]
    async fn runtime_with_wrong_digest_is_rejected_and_nothing_is_installed() {
        let tarball = lemonade_tarball();
        let url = serve(tarball.clone()).await;
        let tmp = tempfile::tempdir().unwrap();
        let wrong = format!("sha256:{}", "0".repeat(64));
        let a = asset(url, Some(wrong), tarball.len() as u64);
        let err = install_asset("v9.9.9", &a, tmp.path(), &|_| {}, &AtomicBool::new(false))
            .await
            .unwrap_err();
        assert!(err.contains("checksum mismatch"), "{err}");
        assert!(
            !tmp.path().join("lemonade-v9.9.9").exists(),
            "must not unpack an unverified archive"
        );
        assert!(!tmp.path().join("lemonade-current.txt").exists());
        assert!(find_file(tmp.path(), LEMOND_BIN).is_none());
    }

    #[tokio::test]
    async fn runtime_with_correct_digest_installs_and_missing_digest_is_refused() {
        let tarball = lemonade_tarball();
        let url = serve(tarball.clone()).await;
        let right = {
            use sha2::{Digest, Sha256};
            let d: String = Sha256::digest(&tarball)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            format!("sha256:{d}")
        };
        let tmp = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let ok = asset(url.clone(), Some(right), tarball.len() as u64);
        let exe = install_asset("v9.9.9", &ok, tmp.path(), &|_| {}, &cancel)
            .await
            .unwrap();
        assert!(exe.ends_with("lemond"));

        let unpinned = asset(url, None, tarball.len() as u64);
        let err = install_asset("v9.9.8", &unpinned, tmp.path(), &|_| {}, &cancel)
            .await
            .unwrap_err();
        assert!(err.contains("no pinned sha256"), "{err}");
        assert!(!cancel.load(Ordering::SeqCst));
    }
}
