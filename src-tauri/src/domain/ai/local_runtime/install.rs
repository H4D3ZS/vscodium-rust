//! Finding or installing `llama-server`.
//!
//! Lookup order: `LLAMA_SERVER_PATH`, a build we installed earlier, then
//! `PATH`. Installing downloads the official llama.cpp release archive for
//! this hardware (checksum taken from the GitHub asset digest), extracts it
//! under `<data dir>/vscodium-rust/runtime/<tag>-<flavor>/` and records it.

use super::download::{download, ProgressFn};
use super::hardware::HardwareProfile;
use super::{paths, release};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub const SERVER_BIN: &str = if cfg!(windows) { "llama-server.exe" } else { "llama-server" };

fn current_marker() -> PathBuf {
    paths::runtime_dir().join("current.txt")
}

/// First `llama-server` under `root` (release archives nest it one level down).
pub fn find_server(root: &Path) -> Option<PathBuf> {
    walkdir::WalkDir::new(root)
        .max_depth(4)
        .into_iter()
        .filter_map(Result::ok)
        .find(|e| e.file_type().is_file() && e.file_name() == SERVER_BIN)
        .map(|e| e.into_path())
}

/// A usable `llama-server`, if one is present.
pub fn installed_server() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("LLAMA_SERVER_PATH").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let ours = std::fs::read_to_string(current_marker())
        .ok()
        .and_then(|d| find_server(Path::new(d.trim())));
    ours.or_else(on_path)
}

fn on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(SERVER_BIN)).find(|p| p.is_file())
}

pub fn extract(archive: &Path, dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let name = archive.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    if name.ends_with(".zip") {
        extract_zip(file, dest)
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        tar::Archive::new(flate2::read::GzDecoder::new(file)).unpack(dest).map_err(|e| e.to_string())
    } else {
        Err(format!("unsupported archive: {name}"))
    }
}

fn extract_zip(file: std::fs::File, dest: &Path) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        // `enclosed_name` rejects `..` and absolute paths (zip-slip).
        let Some(rel) = entry.enclosed_name().map(Path::to_path_buf) else { continue };
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut f = std::fs::File::create(&out).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut f).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode));
        }
    }
    Ok(())
}

/// Download and extract the right build; returns the `llama-server` path.
pub async fn install(
    hw: &HardwareProfile,
    on_progress: ProgressFn<'_>,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let (tag, flavor, assets) = release::latest_for(hw).await?;
    let dest = paths::runtime_dir().join(format!("{tag}-{flavor:?}").to_lowercase());
    let archives = paths::runtime_dir().join("downloads");
    for asset in &assets {
        let file = download(asset, &archives, on_progress, cancel).await.map_err(|e| e.to_string())?;
        let (src, to) = (file.clone(), dest.clone());
        tokio::task::spawn_blocking(move || extract(&src, &to)).await.map_err(|e| e.to_string())??;
        let _ = std::fs::remove_file(file);
    }
    let server = find_server(&dest).ok_or_else(|| format!("{SERVER_BIN} not found in the release archive"))?;
    std::fs::write(current_marker(), dest.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    Ok(server)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn tar_gz_round_trip_finds_nested_server() {
        let dir = tempfile::tempdir().unwrap();
        let arc = dir.path().join("llama-b1-bin-x.tar.gz");
        let gz = flate2::write::GzEncoder::new(std::fs::File::create(&arc).unwrap(), flate2::Compression::fast());
        let mut b = tar::Builder::new(gz);
        let body = b"#!/bin/sh\n";
        let mut h = tar::Header::new_gnu();
        h.set_size(body.len() as u64);
        h.set_mode(0o755);
        h.set_cksum();
        b.append_data(&mut h, format!("llama-b1/{SERVER_BIN}"), &body[..]).unwrap();
        b.into_inner().unwrap().finish().unwrap();

        let out = dir.path().join("out");
        extract(&arc, &out).unwrap();
        let found = find_server(&out).unwrap();
        assert!(found.ends_with(format!("llama-b1/{SERVER_BIN}")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&found).unwrap().permissions().mode() & 0o111, 0o111);
        }
    }

    #[test]
    fn zip_extracts_and_rejects_path_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let arc = dir.path().join("llama-b1-bin-win.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&arc).unwrap());
        let opts = zip::write::FileOptions::default().unix_permissions(0o755);
        w.start_file(SERVER_BIN, opts).unwrap();
        w.write_all(b"x").unwrap();
        w.start_file("../evil.txt", opts).unwrap();
        w.write_all(b"x").unwrap();
        w.finish().unwrap();

        let out = dir.path().join("out");
        extract(&arc, &out).unwrap();
        assert!(find_server(&out).is_some());
        assert!(!dir.path().join("evil.txt").exists());
    }

    #[test]
    fn unknown_archive_type_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.7z");
        std::fs::write(&f, b"x").unwrap();
        assert!(extract(&f, &dir.path().join("o")).is_err());
    }
}
