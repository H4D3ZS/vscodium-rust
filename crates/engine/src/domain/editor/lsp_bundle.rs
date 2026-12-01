//! Bundled language servers — shipped in `binaries/lsp/` or auto-downloaded to
//! `{app_config}/lsp/`. Covers Rust, TS/JS (web + React Native), Python, Go,
//! Kotlin, Java/Android (jdtls), Flutter/Dart, and Swift (macOS / PATH).

use std::hash::Hash;
use std::path::{Path, PathBuf};

use super::lsp_resolve::{native_sibling, resolve_jdtls_launch, resolve_jdtls_launcher, resolve_swift_launch};

/// Known IDE-managed language servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BundledLspId {
    RustAnalyzer,
    TypeScript,
    Python,
    Go,
    Kotlin,
    Java,
    Dart,
    Swift,
    Cpp,
    CSharp,
    Ruby,
    Php,
    Lua,
    Zig,
    Bash,
    WebMarkup,
    Css,
    Html,
    Elixir,
    R,
}

impl BundledLspId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RustAnalyzer => "rust-analyzer",
            Self::TypeScript => "typescript-language-server",
            Self::Python => "pyright",
            Self::Go => "gopls",
            Self::Kotlin => "kotlin-language-server",
            Self::Java => "jdtls",
            Self::Dart => "dart-language-server",
            Self::Swift => "sourcekit-lsp",
            Self::Cpp => "clangd",
            Self::CSharp => "csharp-ls",
            Self::Ruby => "ruby-lsp",
            Self::Php => "intelephense",
            Self::Lua => "lua-language-server",
            Self::Zig => "zls",
            Self::Bash => "bash-language-server",
            Self::WebMarkup => "vscode-html-language-server",
            Self::Css => "vscodium-css-ls",
            Self::Html => "vscodium-html-ls",
            Self::Elixir => "elixir-ls",
            Self::R => "languageserver",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::RustAnalyzer => "Rust (rust-analyzer)",
            Self::TypeScript => "TypeScript / JavaScript",
            Self::Python => "Python (pyright)",
            Self::Go => "Go (gopls)",
            Self::Kotlin => "Kotlin",
            Self::Java => "Java / Android (jdtls)",
            Self::Dart => "Dart / Flutter",
            Self::Swift => "Swift / iOS",
            Self::Cpp => "C / C++ (clangd)",
            Self::CSharp => "C# / .NET",
            Self::Ruby => "Ruby",
            Self::Php => "PHP",
            Self::Lua => "Lua",
            Self::Zig => "Zig",
            Self::Bash => "Shell / Bash",
            Self::WebMarkup => "HTML / CSS / JSON",
            Self::Css => "CSS / SCSS / Less (native)",
            Self::Html => "HTML (native)",
            Self::Elixir => "Elixir / Phoenix",
            Self::R => "R",
        }
    }

    pub fn stacks(self) -> &'static [&'static str] {
        match self {
            Self::RustAnalyzer => &["Rust", "Tauri"],
            Self::TypeScript => &["Web", "React", "Next.js", "React Native", "Node", "Vue"],
            Self::Python => &["Python", "Django", "FastAPI"],
            Self::Go => &["Go"],
            Self::Kotlin => &["Kotlin", "Android (Gradle)"],
            Self::Java => &["Java", "Android", "Spring"],
            Self::Dart => &["Flutter", "Dart"],
            Self::Swift => &["Swift", "iOS", "macOS"],
            Self::Cpp => &["C", "C++", "CMake", "Embedded"],
            Self::CSharp => &["C#", ".NET", "Unity", "ASP.NET"],
            Self::Ruby => &["Ruby", "Rails"],
            Self::Php => &["PHP", "Laravel", "WordPress"],
            Self::Lua => &["Lua", "Neovim", "Roblox"],
            Self::Zig => &["Zig"],
            Self::Bash => &["Bash", "Shell", "DevOps"],
            Self::WebMarkup => &["HTML", "CSS", "JSON", "Static sites"],
            Self::Css => &["CSS", "SCSS", "Less"],
            Self::Html => &["HTML", "Emmet"],
            Self::Elixir => &["Elixir", "Phoenix", "LiveView"],
            Self::R => &["R", "Data science"],
        }
    }

    fn bundle_dir(self) -> &'static str {
        match self {
            Self::RustAnalyzer => "rust-analyzer",
            Self::TypeScript => "typescript-language-server",
            Self::Python => "pyright",
            Self::Go => "gopls",
            Self::Kotlin => "kotlin-language-server",
            Self::Java => "jdtls",
            Self::Dart => "dart-sdk",
            Self::Swift => "sourcekit-lsp",
            Self::Cpp => "clangd",
            Self::CSharp => "csharp-ls",
            Self::Ruby => "ruby-lsp",
            Self::Php => "intelephense",
            Self::Lua => "lua-language-server",
            Self::Zig => "zls",
            Self::Bash => "bash-language-server",
            Self::WebMarkup => "vscode-html-language-server",
            Self::Css => "vscodium-css-ls",
            Self::Html => "vscodium-html-ls",
            Self::Elixir => "elixir-ls",
            Self::R => "languageserver",
        }
    }

    #[cfg(windows)]
    pub fn exe_leaf(self) -> &'static str {
        match self {
            Self::RustAnalyzer => "rust-analyzer.exe",
            Self::TypeScript => "typescript-language-server.cmd",
            Self::Python => "pyright-langserver.cmd",
            Self::Go => "gopls.exe",
            Self::Kotlin => "kotlin-language-server.exe",
            Self::Java => "jdtls.cmd",
            Self::Dart => "dart.exe",
            Self::Swift => "sourcekit-lsp.exe",
            Self::Cpp => "clangd.exe",
            Self::CSharp => "csharp-ls.exe",
            Self::Ruby => "ruby-lsp.cmd",
            Self::Php => "intelephense.cmd",
            Self::Lua => "lua-language-server.exe",
            Self::Zig => "zls.exe",
            Self::Bash => "bash-language-server.cmd",
            Self::WebMarkup => "vscode-html-language-server.cmd",
            Self::Css => "vscodium-css-ls.exe",
            Self::Html => "vscodium-html-ls.exe",
            Self::Elixir => "elixir-ls.cmd",
            Self::R => "languageserver.cmd",
        }
    }

    /// Unix bundles ship native binaries or executable shell wrappers with no
    /// extension (provisioned by `cargo xtask setup`).
    #[cfg(not(windows))]
    pub fn exe_leaf(self) -> &'static str {
        match self {
            Self::RustAnalyzer => "rust-analyzer",
            Self::TypeScript => "typescript-language-server",
            Self::Python => "pyright-langserver",
            Self::Go => "gopls",
            Self::Kotlin => "kotlin-language-server",
            Self::Java => "jdtls",
            Self::Dart => "dart",
            Self::Swift => "sourcekit-lsp",
            Self::Cpp => "clangd",
            Self::CSharp => "csharp-ls",
            Self::Ruby => "ruby-lsp",
            Self::Php => "intelephense",
            Self::Lua => "lua-language-server",
            Self::Zig => "zls",
            Self::Bash => "bash-language-server",
            Self::WebMarkup => "vscode-html-language-server",
            Self::Css => "vscodium-css-ls",
            Self::Html => "vscodium-html-ls",
            Self::Elixir => "elixir-ls",
            Self::R => "languageserver",
        }
    }

    pub fn path_fallbacks(self) -> &'static [&'static str] {
        match self {
            Self::RustAnalyzer => &["rust-analyzer"],
            Self::TypeScript => &["typescript-language-server", "tsserver"],
            Self::Python => &["pyright-langserver", "pylsp", "python-lsp-server"],
            Self::Go => &["gopls"],
            Self::Kotlin => &["kotlin-language-server"],
            Self::Java => &["jdtls"],
            Self::Dart => &["dart"],
            Self::Swift => &["sourcekit-lsp"],
            Self::Cpp => &["clangd"],
            Self::CSharp => &["csharp-ls", "OmniSharp"],
            Self::Ruby => &["ruby-lsp", "solargraph"],
            Self::Php => &["intelephense", "phpactor"],
            Self::Lua => &["lua-language-server"],
            Self::Zig => &["zls"],
            Self::Bash => &["bash-language-server"],
            Self::WebMarkup => &["vscode-html-language-server"],
            Self::Css => &["vscodium-css-ls"],
            Self::Html => &["vscodium-html-ls"],
            Self::Elixir => &["elixir-ls"],
            Self::R => &["R", "languageserver"],
        }
    }
}

pub fn bundled_id_from_str(s: &str) -> Option<BundledLspId> {
    all_bundled_lsp_ids()
        .iter()
        .copied()
        .find(|id| id.as_str() == s)
}

pub fn all_bundled_lsp_ids() -> &'static [BundledLspId] {
    &[
        BundledLspId::RustAnalyzer,
        BundledLspId::TypeScript,
        BundledLspId::Python,
        BundledLspId::Go,
        BundledLspId::Kotlin,
        BundledLspId::Java,
        BundledLspId::Dart,
        BundledLspId::Swift,
        BundledLspId::Cpp,
        BundledLspId::CSharp,
        BundledLspId::Ruby,
        BundledLspId::Php,
        BundledLspId::Lua,
        BundledLspId::Zig,
        BundledLspId::Bash,
        BundledLspId::WebMarkup,
        BundledLspId::Css,
        BundledLspId::Html,
        BundledLspId::Elixir,
        BundledLspId::R,
    ]
}

/// Search roots next to the IDE exe (installer layout).
pub fn installer_lsp_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.join("binaries").join("lsp"));
            roots.push(dir.join("resources").join("binaries").join("lsp"));
            roots.push(dir.join("lsp"));
        }
    }
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        roots.push(PathBuf::from(manifest).join("binaries").join("lsp"));
    }
    roots
}

fn cache_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("lsp")
}

fn all_roots(config_dir: &Path) -> Vec<PathBuf> {
    let mut roots = installer_lsp_roots();
    roots.push(cache_dir(config_dir));
    roots
}

/// Resolve a bundled / cached server executable (no download).
pub fn resolve_bundled_exe(id: BundledLspId, config_dir: &Path) -> Option<PathBuf> {
    let leaf = id.exe_leaf();
    let roots = all_roots(config_dir);

    if id == BundledLspId::Java {
        return resolve_jdtls_launcher(&roots);
    }

    if id == BundledLspId::Dart {
        for root in &roots {
            let dart = root.join("dart-sdk").join("bin").join("dart.exe");
            if dart.is_file() {
                return Some(dart);
            }
            let nested = root.join("dart-sdk").join("dart-sdk").join("bin").join("dart.exe");
            if nested.is_file() {
                return Some(nested);
            }
        }
        return None;
    }

    for root in &roots {
        let direct = root.join(leaf);
        if direct.is_file() {
            return Some(direct);
        }
        let nested = root.join(id.bundle_dir()).join(leaf);
        if nested.is_file() {
            return Some(nested);
        }
        if matches!(id, BundledLspId::Kotlin) {
            let alt = root.join(id.bundle_dir()).join("bin").join("kotlin-language-server.exe");
            if alt.is_file() {
                return Some(alt);
            }
        }
    }

    let cached = cache_dir(config_dir).join(id.bundle_dir()).join(leaf);
    if cached.is_file() {
        return Some(cached);
    }
    None
}

pub struct ResolvedLaunch {
    pub id: String,
    pub command: String,
    pub args: Vec<String>,
    pub source: String,
}

pub fn resolve_launch(
    id: BundledLspId,
    config_dir: &Path,
    workspace_root: Option<&Path>,
) -> Option<ResolvedLaunch> {
    let roots = all_roots(config_dir);

    if id == BundledLspId::Java {
        return resolve_jdtls_launch(config_dir, workspace_root, &roots);
    }

    if id == BundledLspId::Swift {
        return resolve_swift_launch(&roots);
    }

    if id == BundledLspId::Dart {
        if let Some(dart) = resolve_bundled_exe(id, config_dir) {
            return Some(ResolvedLaunch {
                id: id.as_str().to_string(),
                command: dart.to_string_lossy().to_string(),
                args: vec![
                    "language-server".into(),
                    "--protocol=lsp".into(),
                ],
                source: "bundled".into(),
            });
        }
    }

    if let Some(exe) = resolve_bundled_exe(id, config_dir) {
        let (command, args) = launch_for_path(id, &exe)?;
        return Some(ResolvedLaunch {
            id: id.as_str().to_string(),
            command,
            args,
            source: "bundled".into(),
        });
    }

    if let Some(exe) = native_sibling(id) {
        return Some(ResolvedLaunch {
            id: id.as_str().to_string(),
            command: exe.to_string_lossy().to_string(),
            args: vec![],
            source: "bundled".into(),
        });
    }

    // PATH fallback (dev machines with global installs — VS Code / SDK PATH)
    for name in id.path_fallbacks() {
        if let Ok(cmd) = crate::domain::services::runtime_env::which(name) {
            let p = cmd.to_string_lossy().to_string();
            if let Some((command, args)) = launch_for_path(id, Path::new(&p)) {
                return Some(ResolvedLaunch {
                    id: id.as_str().to_string(),
                    command,
                    args,
                    source: "path".into(),
                });
            }
        }
    }
    None
}
fn launch_for_path(id: BundledLspId, path: &Path) -> Option<(String, Vec<String>)> {
    match id {
        BundledLspId::RustAnalyzer | BundledLspId::Go | BundledLspId::Kotlin
        | BundledLspId::Cpp | BundledLspId::CSharp | BundledLspId::Lua | BundledLspId::Zig => {
            Some((path.to_string_lossy().to_string(), vec![]))
        }
        BundledLspId::TypeScript | BundledLspId::Python | BundledLspId::Ruby | BundledLspId::Php
        | BundledLspId::Bash | BundledLspId::WebMarkup | BundledLspId::Elixir | BundledLspId::R => {
            if path.extension().and_then(|e| e.to_str()) == Some("cmd") {
                Some((
                    "cmd".into(),
                    vec!["/C".into(), path.to_string_lossy().to_string(), "--stdio".into()],
                ))
            } else {
                Some((path.to_string_lossy().to_string(), vec!["--stdio".into()]))
            }
        }
        BundledLspId::Dart => Some((
            path.to_string_lossy().to_string(),
            vec!["language-server".into(), "--protocol=lsp".into()],
        )),
        BundledLspId::Css | BundledLspId::Html => Some((path.to_string_lossy().to_string(), vec![])),
        BundledLspId::Java | BundledLspId::Swift => None,
    }
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) {}
