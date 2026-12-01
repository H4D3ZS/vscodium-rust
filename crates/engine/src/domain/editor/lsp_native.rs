//! Built-in native language servers (pure Rust, no Node): `vscodium-json-ls` for
//! JSON/JSONC and `vscodium-yaml-ls` for YAML. They are the default servers for
//! those languages; the npm/Open VSX servers stay available as catalog presets.
//! Sources: `crates/ls-json`, `crates/ls-yaml` (build with `cargo xtask build-ls`).

use crate::lsp_bundle::{installer_lsp_roots, ResolvedLaunch};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NativeLsp {
    Json,
    Yaml,
}

pub const ALL: &[NativeLsp] = &[NativeLsp::Json, NativeLsp::Yaml];

impl NativeLsp {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Json => "vscodium-json-ls",
            Self::Yaml => "vscodium-yaml-ls",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Json => "JSON / JSONC (native)",
            Self::Yaml => "YAML (native)",
        }
    }

    pub fn stacks(self) -> &'static [&'static str] {
        match self {
            Self::Json => &["JSON", "package.json", "tsconfig"],
            Self::Yaml => &["YAML", "GitHub Actions", "Docker Compose", "Kubernetes"],
        }
    }

    fn exe_leaf(self) -> String {
        format!("{}{}", self.as_str(), std::env::consts::EXE_SUFFIX)
    }
}

/// Server for an LSP language id (`json`, `jsonc`, `yaml`).
pub fn native_for_language(lang: &str) -> Option<NativeLsp> {
    match lang.to_ascii_lowercase().as_str() {
        "json" | "jsonc" => Some(NativeLsp::Json),
        "yaml" | "yml" => Some(NativeLsp::Yaml),
        _ => None,
    }
}

/// Server for a file extension (without the dot).
pub fn native_for_extension(ext: &str) -> Option<NativeLsp> {
    match ext.to_ascii_lowercase().as_str() {
        "json" | "jsonc" => Some(NativeLsp::Json),
        "yaml" | "yml" => Some(NativeLsp::Yaml),
        _ => None,
    }
}

fn search_roots(config_dir: &Path) -> Vec<PathBuf> {
    let mut roots = installer_lsp_roots();
    roots.push(config_dir.join("lsp"));
    if let Ok(exe) = std::env::current_exe() {
        roots.extend(exe.parent().map(Path::to_path_buf));
    }
    roots
}

/// Locate the server binary: installer/`binaries/lsp`, the config cache, next to
/// the IDE executable, then `PATH`.
pub fn resolve_exe(id: NativeLsp, config_dir: &Path) -> Option<(PathBuf, &'static str)> {
    if let Some(p) = find_in_roots(id, &search_roots(config_dir)) {
        return Some((p, "bundled"));
    }
    crate::domain::services::runtime_env::which(id.as_str())
        .ok()
        .map(|p| (p, "path"))
}

/// First `<root>/<exe>` or `<root>/<id>/<exe>` that exists, in root order.
fn find_in_roots(id: NativeLsp, roots: &[PathBuf]) -> Option<PathBuf> {
    let leaf = id.exe_leaf();
    roots
        .iter()
        .flat_map(|root| [root.join(&leaf), root.join(id.as_str()).join(&leaf)])
        .find(|p| p.is_file())
}

pub fn resolve_launch(id: NativeLsp, config_dir: &Path) -> Option<ResolvedLaunch> {
    let (exe, source) = resolve_exe(id, config_dir)?;
    Some(ResolvedLaunch {
        id: id.as_str().to_string(),
        command: exe.to_string_lossy().into_owned(),
        args: Vec::new(),
        source: source.into(),
    })
}

/// Launch command for a file extension, if a native server covers it and is installed.
pub fn launch_for_extension(ext: &str, config_dir: &Path) -> Option<ResolvedLaunch> {
    resolve_launch(native_for_extension(ext)?, config_dir)
}

/// Workspace evidence that a native server is useful: `(server, score, reason)`.
pub fn workspace_candidates(root: &Path) -> Vec<(NativeLsp, u8, &'static str)> {
    let has = |rel: &str| root.join(rel).is_file();
    let mut out = Vec::new();
    if [
        "package.json",
        "tsconfig.json",
        "composer.json",
        ".eslintrc.json",
        "deno.json",
    ]
    .iter()
    .any(|f| has(f))
    {
        out.push((
            NativeLsp::Json,
            60,
            "JSON config files (package.json, tsconfig.json)",
        ));
    }
    let yaml_marker = [
        "docker-compose.yml",
        "docker-compose.yaml",
        "compose.yaml",
        "compose.yml",
        "pubspec.yaml",
        "action.yml",
    ]
    .iter()
    .any(|f| has(f));
    if yaml_marker || root.join(".github/workflows").is_dir() {
        out.push((NativeLsp::Yaml, 60, "YAML config (workflows, compose)"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_and_extensions_map_to_native_servers() {
        for l in ["json", "jsonc", "JSON"] {
            assert_eq!(native_for_language(l), Some(NativeLsp::Json));
        }
        for l in ["yaml", "yml"] {
            assert_eq!(native_for_language(l), Some(NativeLsp::Yaml));
            assert_eq!(native_for_extension(l), Some(NativeLsp::Yaml));
        }
        assert_eq!(native_for_extension("rs"), None);
    }

    #[test]
    fn finds_in_root_order_including_per_server_subdir() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let roots = [a.path().to_path_buf(), b.path().to_path_buf()];
        assert_eq!(find_in_roots(NativeLsp::Json, &roots), None);
        let nested = b.path().join("vscodium-json-ls");
        std::fs::create_dir_all(&nested).unwrap();
        let in_b = nested.join(NativeLsp::Json.exe_leaf());
        std::fs::write(&in_b, b"x").unwrap();
        assert_eq!(find_in_roots(NativeLsp::Json, &roots), Some(in_b));
        let in_a = a.path().join(NativeLsp::Json.exe_leaf());
        std::fs::write(&in_a, b"x").unwrap();
        assert_eq!(find_in_roots(NativeLsp::Json, &roots), Some(in_a));
    }

    #[test]
    fn launch_carries_no_args_and_config_dir_is_searched() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("lsp")).unwrap();
        std::fs::write(
            dir.path().join("lsp").join(NativeLsp::Json.exe_leaf()),
            b"x",
        )
        .unwrap();
        assert!(search_roots(dir.path()).contains(&dir.path().join("lsp")));
        let l = launch_for_extension("jsonc", dir.path()).expect("resolves");
        assert_eq!(l.id, "vscodium-json-ls");
        assert!(l.args.is_empty());
        assert_eq!(l.source, "bundled");
    }

    #[test]
    fn workspace_markers() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".github/workflows")).unwrap();
        std::fs::write(dir.path().join("tsconfig.json"), "{}").unwrap();
        let c = workspace_candidates(dir.path());
        assert!(c.iter().any(|(i, _, _)| *i == NativeLsp::Json));
        assert!(c.iter().any(|(i, _, _)| *i == NativeLsp::Yaml));
    }
}
