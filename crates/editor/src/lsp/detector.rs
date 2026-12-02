//! Discover built-in and standalone language servers.

use core_kit::runtime_env::resolve_tool;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedLsp {
    pub language: String,
    pub command: String,
    pub args: Vec<String>,
}

fn lsp_search_roots(executable: &Path) -> Vec<PathBuf> {
    executable
        .ancestors()
        .skip(1)
        .take(8)
        .flat_map(|dir| {
            [
                dir.join("binaries/lsp"),
                dir.join("Resources/binaries/lsp"),
                dir.join("resources/binaries/lsp"),
                dir.join("release-bundle/binaries/lsp"),
                dir.join("crates/engine/binaries/lsp"),
            ]
        })
        .collect()
}

fn resolve_server(roots: &[PathBuf], name: &str) -> Option<PathBuf> {
    let mut names = vec![name.to_owned()];
    if cfg!(windows) {
        names.extend([format!("{name}.exe"), format!("{name}.cmd")]);
    }
    for root in roots {
        for file in &names {
            for path in [root.join(name).join(file), root.join(file)] {
                if let Some(path) = path.to_str().and_then(|p| resolve_tool(&[p], None)) {
                    return Some(path);
                }
            }
        }
        if name == "lua-language-server" {
            let path = root.join(name).join("bin").join(if cfg!(windows) {
                "lua-language-server.exe"
            } else {
                name
            });
            if let Some(path) = path.to_str().and_then(|p| resolve_tool(&[p], None)) {
                return Some(path);
            }
        }
    }
    resolve_tool(&[name], None).filter(|path| path.is_absolute())
}

/// Detect available language servers on the host or bundled in the distribution.
/// Entries for the same language are tried in order.
pub fn detect_language_servers() -> Vec<DetectedLsp> {
    let roots = std::env::current_exe()
        .map(|exe| lsp_search_roots(&exe))
        .unwrap_or_default();
    SERVER_COMMANDS
        .iter()
        .filter_map(|&(language, name, args)| {
            Some(DetectedLsp {
                language: language.into(),
                command: resolve_server(&roots, name)?.to_str()?.into(),
                args: args.iter().map(|arg| (*arg).into()).collect(),
            })
        })
        .collect()
}

const SERVER_COMMANDS: &[(&str, &str, &[&str])] = &[
    ("rust", "rust-analyzer", &[]),
    ("python", "ty", &["server"]),
    ("python", "pyright-langserver", &["--stdio"]),
    ("python", "pylsp", &[]),
    ("typescript", "tsrs", &["--lsp", "--stdio"]),
    ("typescript", "tsgo", &["--lsp", "--stdio"]),
    ("typescript", "typescript-language-server", &["--stdio"]),
    ("cpp", "clangd", &[]),
    ("zig", "zls", &[]),
    ("lua", "lua-language-server", &[]),
    ("bash", "bash-language-server", &["start"]),
    ("go", "gopls", &[]),
    ("toml", "taplo", &["lsp", "stdio"]),
    ("markdown", "marksman", &["server"]),
    ("swift", "sourcekit-lsp", &[]),
    ("html", "vscodium-html-ls", &[]),
    ("css", "vscodium-css-ls", &[]),
    ("json", "vscodium-json-ls", &[]),
    ("yaml", "vscodium-yaml-ls", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_mac_resources_and_repository_staging() {
        let exe = Path::new("/Applications/VSCodium.app/Contents/MacOS/vscodium");
        assert!(lsp_search_roots(exe).contains(&PathBuf::from(
            "/Applications/VSCodium.app/Contents/Resources/binaries/lsp"
        )));
        let exe = Path::new("/repo/target/debug/deps/editor-123");
        assert!(lsp_search_roots(exe).contains(&PathBuf::from("/repo/crates/engine/binaries/lsp")));
    }
}
