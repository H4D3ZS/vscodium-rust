//! Launch resolvers for servers with multi-file layouts (jdtls, sourcekit-lsp)
//! and for native Rust servers built next to the IDE binary.

use super::lsp_bundle::{BundledLspId, ResolvedLaunch};
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

fn resolve_jre_java(roots: &[PathBuf]) -> Option<PathBuf> {
    for root in roots {
        let java = root.join("jre").join("bin").join("java.exe");
        if java.is_file() {
            return Some(java);
        }
        let nested = root.join("jre").join("jdk-17").join("bin").join("java.exe");
        if nested.is_file() {
            return Some(nested);
        }
    }
    crate::domain::services::runtime_env::which("java").ok()
}

pub(super) fn resolve_jdtls_launcher(roots: &[PathBuf]) -> Option<PathBuf> {
    for root in roots {
        let plugins = root.join("jdtls").join("plugins");
        if !plugins.is_dir() {
            continue;
        }
        if let Ok(rd) = fs::read_dir(&plugins) {
            for entry in rd.flatten() {
                let name = entry.file_name();
                let n = name.to_string_lossy();
                if n.starts_with("org.eclipse.equinox.launcher_") && n.ends_with(".jar") {
                    return Some(entry.path());
                }
            }
        }
    }
    None
}

fn jdtls_config_dir(roots: &[PathBuf]) -> Option<PathBuf> {
    for root in roots {
        #[cfg(windows)]
        let cfg = root.join("jdtls").join("config_win");
        #[cfg(target_os = "macos")]
        let cfg = root.join("jdtls").join("config_mac");
        #[cfg(all(unix, not(target_os = "macos")))]
        let cfg = root.join("jdtls").join("config_linux");
        if cfg.is_dir() {
            return Some(cfg);
        }
    }
    None
}

fn jdtls_workspace_data(config_dir: &Path, workspace_root: &Path) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    workspace_root.to_string_lossy().hash(&mut hasher);
    let hash = hasher.finish();
    let dir = config_dir
        .join("jdtls-workspaces")
        .join(format!("{:016x}", hash));
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Native Rust servers (`vscodium-css-ls`, `vscodium-html-ls`) built next to the IDE binary.
pub(super) fn native_sibling(id: BundledLspId) -> Option<PathBuf> {
    if !matches!(id, BundledLspId::Css | BundledLspId::Html) {
        return None;
    }
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let exe = dir.join(id.exe_leaf());
    exe.is_file().then_some(exe)
}

pub(super) fn resolve_jdtls_launch(
    config_dir: &Path,
    workspace_root: Option<&Path>,
    roots: &[PathBuf],
) -> Option<ResolvedLaunch> {
    let java = resolve_jre_java(roots)?;
    let launcher = resolve_jdtls_launcher(roots)?;
    let config = jdtls_config_dir(roots)?;
    let data = workspace_root
        .map(|r| jdtls_workspace_data(config_dir, r))
        .unwrap_or_else(|| config_dir.join("jdtls-workspaces").join("default"));
    let _ = fs::create_dir_all(&data);

    Some(ResolvedLaunch {
        id: BundledLspId::Java.as_str().to_string(),
        command: java.to_string_lossy().to_string(),
        args: vec![
            "-Declipse.application=org.eclipse.jdt.ls.core.id1".into(),
            "-Dosgi.bundles.defaultStartLevel=4".into(),
            "-Declipse.product=org.eclipse.jdt.ls.core.product".into(),
            "-Xmx1G".into(),
            "--add-modules=ALL-SYSTEM".into(),
            "--add-opens".into(),
            "java.base/java.util=ALL-UNNAMED".into(),
            "--add-opens".into(),
            "java.base/java.lang=ALL-UNNAMED".into(),
            "-jar".into(),
            launcher.to_string_lossy().to_string(),
            "-configuration".into(),
            config.to_string_lossy().to_string(),
            "-data".into(),
            data.to_string_lossy().to_string(),
        ],
        source: "bundled".into(),
    })
}

pub(super) fn resolve_swift_launch(roots: &[PathBuf]) -> Option<ResolvedLaunch> {
    let leaf = if cfg!(windows) {
        "sourcekit-lsp.exe"
    } else {
        "sourcekit-lsp"
    };
    for root in roots {
        let exe = root.join("sourcekit-lsp").join(leaf);
        if exe.is_file() {
            return Some(ResolvedLaunch {
                id: BundledLspId::Swift.as_str().to_string(),
                command: exe.to_string_lossy().to_string(),
                args: vec![],
                source: "bundled".into(),
            });
        }
    }
    #[cfg(target_os = "macos")]
    {
        if crate::domain::services::runtime_env::which("sourcekit-lsp").is_ok() {
            return Some(ResolvedLaunch {
                id: BundledLspId::Swift.as_str().to_string(),
                command: "xcrun".into(),
                args: vec!["sourcekit-lsp".into()],
                source: "xcode".into(),
            });
        }
    }
    crate::domain::services::runtime_env::which("sourcekit-lsp")
        .ok()
        .map(|p| ResolvedLaunch {
            id: BundledLspId::Swift.as_str().to_string(),
            command: p.to_string_lossy().to_string(),
            args: vec![],
            source: "path".into(),
        })
}
