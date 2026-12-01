//! Locating debug adapters on the user's machine. Nothing is bundled.

use crate::error::{DapError, Result};
use crate::transport::{Adapter, Spawn, StdioAdapter, TcpAdapter};
use core_kit::runtime_env::resolve_tool;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterKind {
    /// Rust, C, C++: lldb-dap, else CodeLLDB.
    Lldb,
    Debugpy,
    JsDebug,
    Delve,
}

/// Which launch-config shape the resolved binary expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    LldbDap,
    CodeLldb,
    Other,
}

pub struct Resolved {
    pub adapter: Box<dyn Adapter>,
    pub flavor: Flavor,
}

impl AdapterKind {
    /// Map a launch.json `type`.
    pub fn from_type(t: &str) -> Option<Self> {
        match t {
            "lldb" | "codelldb" | "lldb-dap" | "cppdbg" | "cppvsdbg" => Some(Self::Lldb),
            "python" | "debugpy" => Some(Self::Debugpy),
            "node" | "pwa-node" | "node-terminal" => Some(Self::JsDebug),
            "go" | "delve" => Some(Self::Delve),
            _ => None,
        }
    }

    /// Pick by file extension.
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext {
            "rs" | "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" => Some(Self::Lldb),
            "py" => Some(Self::Debugpy),
            "js" | "mjs" | "cjs" | "ts" => Some(Self::JsDebug),
            "go" => Some(Self::Delve),
            _ => None,
        }
    }

    pub fn install_hint(self) -> &'static str {
        match self {
            Self::Lldb => "No LLDB debug adapter found. Install LLVM (macOS: `brew install llvm` or Xcode command line tools; Linux: your distro's `lldb` package) so `lldb-dap` is on PATH, or install CodeLLDB (`codelldb` on PATH). Rust toolchain via rustup. Set LLDB_DAP to override.",
            Self::Debugpy => "debugpy not found for python3. Install it: `python3 -m pip install debugpy`.",
            Self::JsDebug => "js-debug not found. Needs Node on PATH and the vscode-js-debug DAP server: download a release of microsoft/vscode-js-debug and set JS_DEBUG_PATH to its src/dapDebugServer.js (or install the VS Code JS Debug extension).",
            Self::Delve => "Delve not found. Install it: `go install github.com/go-delve/delve/cmd/dlv@latest` (or `brew install delve`).",
        }
    }

    /// Find the adapter binary and describe how to start it.
    pub fn resolve(self, cwd: &Path) -> Result<Resolved> {
        let missing = || DapError::NotInstalled(self.install_hint().to_string());
        let cwd = Some(cwd.to_path_buf());
        match self {
            Self::Lldb => resolve_lldb(cwd).ok_or_else(missing),
            Self::Debugpy => resolve_debugpy(cwd).ok_or_else(missing),
            Self::JsDebug => resolve_js_debug(cwd).ok_or_else(missing),
            Self::Delve => {
                let program = resolve_tool(&["dlv"], Some("DLV_PATH")).ok_or_else(missing)?;
                let args = vec!["dap".into(), "--listen=127.0.0.1:{port}".into()];
                Ok(tcp("delve", Spawn { program, args, cwd }, Flavor::Other))
            }
        }
    }
}

fn tcp(label: &str, spawn: Spawn, flavor: Flavor) -> Resolved {
    Resolved { adapter: Box::new(TcpAdapter { label: label.into(), spawn }), flavor }
}

fn stdio(label: &str, spawn: Spawn, flavor: Flavor) -> Resolved {
    Resolved { adapter: Box::new(StdioAdapter { label: label.into(), spawn }), flavor }
}

fn resolve_lldb(cwd: Option<PathBuf>) -> Option<Resolved> {
    let found = resolve_tool(&["lldb-dap", "lldb-vscode"], Some("LLDB_DAP")).or_else(xcrun_lldb_dap);
    if let Some(program) = found {
        return Some(stdio("lldb-dap", Spawn { program, args: vec![], cwd }, Flavor::LldbDap));
    }
    let program = resolve_tool(&["codelldb"], Some("CODELLDB_PATH"))?;
    let args = vec!["--port".into(), "{port}".into()];
    Some(tcp("codelldb", Spawn { program, args, cwd }, Flavor::CodeLldb))
}

/// Xcode ships lldb-dap but not on PATH; `xcrun` knows where.
fn xcrun_lldb_dap() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = std::process::Command::new("xcrun").args(["--find", "lldb-dap"]).output().ok()?;
    let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    (out.status.success() && p.is_file()).then_some(p)
}

fn resolve_debugpy(cwd: Option<PathBuf>) -> Option<Resolved> {
    let py = resolve_tool(&["python3", "python"], Some("DAP_PYTHON"))?;
    let mut probe = std::process::Command::new(&py);
    probe.args(["-c", "import debugpy"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    core_kit::runtime_env::apply_to(&mut probe);
    if !probe.status().ok()?.success() {
        return None;
    }
    let args = vec!["-m".into(), "debugpy.adapter".into()];
    Some(stdio("debugpy", Spawn { program: py, args, cwd }, Flavor::Other))
}

fn resolve_js_debug(cwd: Option<PathBuf>) -> Option<Resolved> {
    let node = resolve_tool(&["node"], Some("NODE_PATH_BIN"))?;
    let script = js_debug_script()?;
    let args = vec![script.to_string_lossy().into_owned(), "{port}".into(), "127.0.0.1".into()];
    Some(tcp("js-debug", Spawn { program: node, args, cwd }, Flavor::Other))
}

fn js_debug_script() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("JS_DEBUG_PATH").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let home = dirs_home()?;
    for ext_dir in [".vscode/extensions", ".cursor/extensions", ".vscode-oss/extensions"] {
        let Ok(rd) = std::fs::read_dir(home.join(ext_dir)) else { continue };
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("ms-vscode.js-debug-") {
                let s = e.path().join("src").join("dapDebugServer.js");
                if s.is_file() {
                    return Some(s);
                }
            }
        }
    }
    None
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_types_and_extensions() {
        assert_eq!(AdapterKind::from_type("lldb"), Some(AdapterKind::Lldb));
        assert_eq!(AdapterKind::from_type("pwa-node"), Some(AdapterKind::JsDebug));
        assert_eq!(AdapterKind::from_type("go"), Some(AdapterKind::Delve));
        assert_eq!(AdapterKind::from_type("java"), None);
        assert_eq!(AdapterKind::from_extension("py"), Some(AdapterKind::Debugpy));
        assert_eq!(AdapterKind::from_extension("rs"), Some(AdapterKind::Lldb));
    }

    #[test]
    fn missing_adapter_gives_install_hint() {
        let hint = AdapterKind::Delve.install_hint();
        assert!(hint.contains("dlv") || hint.contains("delve"));
    }
}
