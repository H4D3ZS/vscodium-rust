//! The claude-bug-bounty MCP preset: off by default, launched with the Python
//! of the isolated venv that `cargo xtask setup --only bug-bounty` creates.

use crate::mcp_registry::McpServerConfig;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const SERVER_NAME: &str = "claude-bug-bounty";
/// Relative to the repo root.
pub const SUBMODULE: &str = "third_party/claude-bug-bounty";
pub const VENV: &str = "tools/venvs/bug-bounty";
const SERVER_SCRIPT: &str = "mcp/bughunter-mcp/server.py";

fn repo_root() -> PathBuf {
    let mut candidates = Vec::new();
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        candidates.extend(
            PathBuf::from(manifest)
                .ancestors()
                .nth(2)
                .map(Path::to_path_buf),
        );
    }
    if let Ok(exe) = std::env::current_exe() {
        candidates.extend(exe.parent().map(Path::to_path_buf));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd);
    }
    let found = candidates.iter().find(|c| c.join(SUBMODULE).is_dir());
    found.or(candidates.first()).cloned().unwrap_or_default()
}

fn venv_python(root: &Path) -> PathBuf {
    let venv = root.join(VENV);
    match cfg!(windows) {
        true => venv.join("Scripts").join("python.exe"),
        false => venv.join("bin").join("python"),
    }
}

/// Disabled until the user enables it. Runs from the submodule directory.
pub fn preset_at(root: &Path) -> McpServerConfig {
    McpServerConfig::Stdio {
        command: venv_python(root).to_string_lossy().into_owned(),
        args: vec![SERVER_SCRIPT.into()],
        // Upstream's own auto-approve stays off; our guard is the approver.
        env: [("BBHUNT_MCP_APPROVE".to_string(), "0".to_string())].into(),
        cwd: Some(root.join(SUBMODULE).to_string_lossy().into_owned()),
        enabled: false,
    }
}

pub fn preset() -> McpServerConfig {
    preset_at(&repo_root())
}

/// Matches by name or launch command, so renaming the entry keeps it guarded.
pub fn is_bug_bounty_config(name: &str, config: &McpServerConfig) -> bool {
    let mentions = |s: &str| {
        let lower = s.to_ascii_lowercase();
        lower.contains("bug-bounty") || lower.contains("bughunter")
    };
    mentions(name)
        || match config {
            McpServerConfig::Stdio {
                command, args, cwd, ..
            } => {
                mentions(command)
                    || args.iter().any(|a| mentions(a))
                    || cwd.as_deref().is_some_and(mentions)
            }
            McpServerConfig::Http { server_url, .. } => mentions(server_url),
        }
}

/// Catches a wrapper whose config never mentions the harness.
pub fn advertises_bug_bounty(tools: &[Value]) -> bool {
    tools.iter().any(|t| {
        t["name"]
            .as_str()
            .is_some_and(|n| n.starts_with("bughunter_"))
    })
}

/// External tools upstream's `install_tools.sh` installs (Homebrew + `go
/// install`). We never run that script: install what you need yourself.
pub const EXPECTED_EXTERNAL_TOOLS: &[&str] = &[
    "nmap",
    "subfinder",
    "httpx",
    "nuclei",
    "ffuf",
    "amass",
    "gau",
    "dalfox",
    "subjack",
];
