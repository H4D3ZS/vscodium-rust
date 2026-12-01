//! Agent registry: built-in presets plus user-defined agents from
//! `<config dir>/vscodium-rust/acp_agents.json`:
//!
//! ```json
//! { "agents": [ { "id": "my-agent", "name": "My Agent", "command": "my-agent",
//!                 "args": ["--acp"], "env": { "KEY": "value" } } ] }
//! ```
//!
//! A user entry with the same `id` as a preset replaces it.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSpec {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Shown when `command` is not installed.
    #[serde(default)]
    pub install_hint: Option<String>,
}

#[derive(Debug)]
pub enum AcpError {
    BinaryNotFound {
        command: String,
        hint: Option<String>,
    },
    Config(String),
    Protocol(String),
}

impl fmt::Display for AcpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BinaryNotFound { command, hint } => {
                write!(f, "agent binary `{command}` was not found on PATH")?;
                if let Some(h) = hint {
                    write!(f, ". {h}")?;
                }
                Ok(())
            }
            Self::Config(m) => write!(f, "ACP agent config error: {m}"),
            Self::Protocol(m) => write!(f, "ACP error: {m}"),
        }
    }
}

impl std::error::Error for AcpError {}

fn preset(id: &str, name: &str, command: &str, args: &[&str], hint: &str) -> AgentSpec {
    AgentSpec {
        id: id.into(),
        name: name.into(),
        command: command.into(),
        args: args.iter().map(|s| s.to_string()).collect(),
        env: BTreeMap::new(),
        install_hint: Some(hint.into()),
    }
}

/// Built-in presets. npx packages are pinned to exact versions (checked on npm
/// 2026-12-01) so a hijacked `latest` is never run. Commands verified against npm and `gemini --help`:
/// the `@zed-industries/*-acp` packages are deprecated in favour of
/// `@agentclientprotocol/*`, and Gemini's `--experimental-acp` is now `--acp`.
pub fn presets() -> Vec<AgentSpec> {
    const NODE: &str = "Install Node.js (provides `npx`) from https://nodejs.org.";
    vec![
        preset(
            "claude-code",
            "Claude Code",
            "npx",
            &["-y", "@agentclientprotocol/claude-agent-acp@0.113.0"],
            NODE,
        ),
        preset(
            "gemini-cli",
            "Gemini CLI",
            "gemini",
            &["--acp"],
            "Install with `npm install -g @google/gemini-cli`.",
        ),
        preset(
            "codex",
            "Codex",
            "npx",
            &["-y", "@agentclientprotocol/codex-acp@2.12.1"],
            NODE,
        ),
    ]
}

pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("vscodium-rust")
        .join("acp_agents.json")
}

#[derive(Deserialize)]
struct ConfigFile {
    #[serde(default)]
    agents: Vec<AgentSpec>,
}

/// Reads user-defined agents. A missing file is not an error.
pub fn load_user_agents(path: &Path) -> Result<Vec<AgentSpec>, AcpError> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(AcpError::Config(format!("{}: {e}", path.display()))),
    };
    serde_json::from_str::<ConfigFile>(&text)
        .map(|c| c.agents)
        .map_err(|e| AcpError::Config(format!("{}: {e}", path.display())))
}

/// Presets, opted-in external agents (see [`super::external`]) and user
/// agents (user wins on equal `id`).
pub fn all_agents(config: &Path) -> Result<Vec<AgentSpec>, AcpError> {
    let mut agents = presets();
    let on = super::external::opted_in(config);
    agents.extend(
        super::external::catalog()
            .into_iter()
            .map(|a| a.spec)
            .filter(|s| on.contains(&s.id)),
    );
    for user in load_user_agents(config)? {
        match agents.iter_mut().find(|a| a.id == user.id) {
            Some(slot) => *slot = user,
            None => agents.push(user),
        }
    }
    Ok(agents)
}

/// Finds `command` as a path or on `PATH` (honouring `PATHEXT` on Windows).
fn find_executable(command: &str) -> Option<PathBuf> {
    let is_file = |p: &Path| p.is_file().then(|| p.to_path_buf());
    let direct = Path::new(command);
    if direct.components().count() > 1 {
        return is_file(direct);
    }
    let exts: Vec<String> = if cfg!(windows) {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT".into());
        std::iter::once(String::new())
            .chain(pathext.split(';').map(str::to_string))
            .collect()
    } else {
        vec![String::new()]
    };
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .flat_map(|dir| exts.iter().map(move |e| dir.join(format!("{command}{e}"))))
        .find_map(|p| is_file(&p))
}

/// Resolves `spec.command` to an executable, with a clear error when missing.
pub fn resolve_binary(spec: &AgentSpec) -> Result<PathBuf, AcpError> {
    find_executable(&spec.command).ok_or_else(|| AcpError::BinaryNotFound {
        command: spec.command.clone(),
        hint: spec.install_hint.clone(),
    })
}
