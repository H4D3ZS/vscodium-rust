// LSP Server Auto-Detection on Host System and Bundled Binaries.

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedLsp {
    pub language: String,
    pub command: String,
    pub args: Vec<String>,
}

fn lsp_search_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        let mut curr = exe.parent();
        for _ in 0..5 {
            if let Some(dir) = curr {
                roots.push(dir.join("binaries").join("lsp"));
                roots.push(dir.join("release-bundle").join("binaries").join("lsp"));
                roots.push(dir.join("release-bundle").join("lsp"));
                roots.push(dir.join("resources").join("binaries").join("lsp"));
                roots.push(dir.to_path_buf());
                curr = dir.parent();
            } else {
                break;
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.join("binaries").join("lsp"));
        roots.push(cwd.join("release-bundle").join("binaries").join("lsp"));
        roots.push(
            cwd.join("crates")
                .join("engine")
                .join("binaries")
                .join("lsp"),
        );
        roots.push(cwd);
    }
    roots
}

fn resolve_bundled_lsp(sub_dir: &str, file_names: &[&str]) -> Option<PathBuf> {
    for root in lsp_search_roots() {
        for file in file_names {
            let cand1 = root.join(sub_dir).join(file);
            if cand1.is_file() {
                return Some(cand1);
            }
            let cand2 = root.join(file);
            if cand2.is_file() {
                return Some(cand2);
            }
        }
    }
    None
}

/// Detect available language servers on the host system or bundled in the IDE distribution.
pub fn detect_language_servers() -> Vec<DetectedLsp> {
    let mut servers = Vec::new();

    // Check rust-analyzer (bundled or PATH)
    if let Some(path) =
        resolve_bundled_lsp("rust-analyzer", &["rust-analyzer.exe", "rust-analyzer"])
    {
        servers.push(DetectedLsp {
            language: "rust".to_string(),
            command: path.to_string_lossy().to_string(),
            args: Vec::new(),
        });
    } else if is_command_available("rust-analyzer") {
        servers.push(DetectedLsp {
            language: "rust".to_string(),
            command: "rust-analyzer".to_string(),
            args: Vec::new(),
        });
    }

    // Check Python servers (pyright bundled or PATH)
    if let Some(path) = resolve_bundled_lsp(
        "pyright",
        &[
            "pyright-langserver.cmd",
            "pyright-langserver.exe",
            "pyright-langserver",
        ],
    ) {
        servers.push(DetectedLsp {
            language: "python".to_string(),
            command: path.to_string_lossy().to_string(),
            args: vec!["--stdio".to_string()],
        });
    } else if is_command_available("pyright-langserver") {
        servers.push(DetectedLsp {
            language: "python".to_string(),
            command: "pyright-langserver".to_string(),
            args: vec!["--stdio".to_string()],
        });
    } else if is_command_available("pylsp") {
        servers.push(DetectedLsp {
            language: "python".to_string(),
            command: "pylsp".to_string(),
            args: Vec::new(),
        });
    }

    // Check TypeScript / JavaScript (bundled or PATH)
    if let Some(path) = resolve_bundled_lsp(
        "typescript-language-server",
        &[
            "typescript-language-server.cmd",
            "typescript-language-server.exe",
            "typescript-language-server",
        ],
    ) {
        servers.push(DetectedLsp {
            language: "typescript".to_string(),
            command: path.to_string_lossy().to_string(),
            args: vec!["--stdio".to_string()],
        });
    } else if is_command_available("typescript-language-server") {
        servers.push(DetectedLsp {
            language: "typescript".to_string(),
            command: "typescript-language-server".to_string(),
            args: vec!["--stdio".to_string()],
        });
    }

    // Check C/C++ (clangd bundled or PATH)
    if let Some(path) = resolve_bundled_lsp("clangd", &["clangd.exe", "clangd"]) {
        servers.push(DetectedLsp {
            language: "cpp".to_string(),
            command: path.to_string_lossy().to_string(),
            args: Vec::new(),
        });
    } else if is_command_available("clangd") {
        servers.push(DetectedLsp {
            language: "cpp".to_string(),
            command: "clangd".to_string(),
            args: Vec::new(),
        });
    }

    // Check Zig (zls bundled or PATH)
    if let Some(path) = resolve_bundled_lsp("zls", &["zls.exe", "zls"]) {
        servers.push(DetectedLsp {
            language: "zig".to_string(),
            command: path.to_string_lossy().to_string(),
            args: Vec::new(),
        });
    } else if is_command_available("zls") {
        servers.push(DetectedLsp {
            language: "zig".to_string(),
            command: "zls".to_string(),
            args: Vec::new(),
        });
    }

    // Check Lua (lua-language-server bundled or PATH)
    if let Some(path) = resolve_bundled_lsp(
        "lua-language-server",
        &[
            "lua-language-server.exe",
            "lua-language-server",
            "bin/lua-language-server.exe",
        ],
    ) {
        servers.push(DetectedLsp {
            language: "lua".to_string(),
            command: path.to_string_lossy().to_string(),
            args: Vec::new(),
        });
    } else if is_command_available("lua-language-server") {
        servers.push(DetectedLsp {
            language: "lua".to_string(),
            command: "lua-language-server".to_string(),
            args: Vec::new(),
        });
    }

    // Check Bash (bash-language-server bundled or PATH)
    if let Some(path) = resolve_bundled_lsp(
        "bash-language-server",
        &[
            "bash-language-server.cmd",
            "bash-language-server.exe",
            "bash-language-server",
        ],
    ) {
        servers.push(DetectedLsp {
            language: "bash".to_string(),
            command: path.to_string_lossy().to_string(),
            args: vec!["start".to_string()],
        });
    } else if is_command_available("bash-language-server") {
        servers.push(DetectedLsp {
            language: "bash".to_string(),
            command: "bash-language-server".to_string(),
            args: vec!["start".to_string()],
        });
    }

    // Check Go (gopls bundled or PATH)
    if let Some(path) = resolve_bundled_lsp("gopls", &["gopls.exe", "gopls"]) {
        servers.push(DetectedLsp {
            language: "go".to_string(),
            command: path.to_string_lossy().to_string(),
            args: Vec::new(),
        });
    } else if is_command_available("gopls") {
        servers.push(DetectedLsp {
            language: "go".to_string(),
            command: "gopls".to_string(),
            args: Vec::new(),
        });
    }

    // Native Rust web servers: default for HTML / CSS / SCSS / Less (no Node).
    for (language, bin) in NATIVE_WEB {
        let win = format!("{bin}.exe");
        let command = match resolve_bundled_lsp(bin, &[win.as_str(), bin]) {
            Some(path) => path.to_string_lossy().to_string(),
            None if is_command_available(bin) => bin.to_string(),
            None => continue,
        };
        servers.push(DetectedLsp {
            language: language.to_string(),
            command,
            args: Vec::new(),
        });
    }

    servers
}

/// (language id, server binary) for the in-tree HTML and CSS language servers.
const NATIVE_WEB: [(&str, &str); 4] = [
    ("html", "vscodium-html-ls"),
    ("css", "vscodium-css-ls"),
    ("scss", "vscodium-css-ls"),
    ("less", "vscodium-css-ls"),
];

fn is_command_available(cmd: &str) -> bool {
    let path_var = match std::env::var_os("PATH") {
        Some(p) => p,
        None => return false,
    };

    let extensions: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat", ""]
    } else {
        &[""]
    };

    for dir in std::env::split_paths(&path_var) {
        for ext in extensions {
            let candidate = dir.join(format!("{cmd}{ext}"));
            if candidate.is_file() {
                return true;
            }
        }
    }
    false
}
