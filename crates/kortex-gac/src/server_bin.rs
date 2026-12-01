//! Locate the `llama-server` binary.
//!
//! Order: explicit path, bundled copies next to the working directory or the
//! running executable, then `core_kit::runtime_env::resolve_tool` (the
//! `LLAMA_SERVER` env var, then the login shell's `PATH`).

use anyhow::{anyhow, Result};
use core_kit::runtime_env::resolve_tool;
use std::path::{Path, PathBuf};

const EXE_NAMES: [&str; 2] = ["llama-server", "llama-server.exe"];
const BUNDLE_DIRS: [&[&str]; 4] = [
    &["kortex", "prism-b9596"],
    &["binaries", "rocmfpx"],
    &["resources", "binaries", "rocmfpx"],
    &["binaries", "kortex"],
];

/// Directories under which bundled server copies are looked for.
fn search_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.clone());
        roots.extend(cwd.parent().map(Path::to_path_buf));
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        roots.push(dir.clone());
        roots.extend(dir.parent().map(Path::to_path_buf));
    }
    roots
}

/// First bundled `llama-server` found under any of `roots`.
fn find_bundled(roots: &[PathBuf]) -> Option<PathBuf> {
    roots.iter().find_map(|root| {
        BUNDLE_DIRS.iter().find_map(|dirs| {
            let dir = dirs.iter().fold(root.clone(), |acc, d| acc.join(d));
            EXE_NAMES.iter().map(|n| dir.join(n)).find(|p| p.is_file())
        })
    })
}

/// Find `llama-server`, honoring an optional explicit override.
pub fn resolve_server_binary(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        return Err(anyhow!("server binary not found at {}", p.display()));
    }
    if let Some(p) = find_bundled(&search_roots()) {
        return Ok(p);
    }
    resolve_tool(&["llama-server"], Some("LLAMA_SERVER")).ok_or_else(|| {
        anyhow!(
            "could not find llama-server on PATH or in a bundled kortex/ or binaries/ directory; \
             set LLAMA_SERVER or pass an explicit path"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_missing_path_is_an_error() {
        let err = resolve_server_binary(Some(Path::new("/nonexistent/llama-server"))).unwrap_err();
        assert!(err.to_string().contains("not found"));
    }

    #[test]
    fn explicit_existing_file_is_returned() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("my-server");
        std::fs::write(&bin, b"").unwrap();
        assert_eq!(resolve_server_binary(Some(&bin)).unwrap(), bin);
    }

    #[test]
    fn bundled_copy_is_found_under_a_root() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("binaries").join("rocmfpx");
        std::fs::create_dir_all(&bundle).unwrap();
        let bin = bundle.join("llama-server");
        std::fs::write(&bin, b"").unwrap();
        assert_eq!(find_bundled(&[dir.path().to_path_buf()]), Some(bin));
        assert_eq!(find_bundled(&[]), None);
    }
}
