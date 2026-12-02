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

/// Integrated Rust ACP harnesses. Each launches an installed executable.
pub fn presets() -> Vec<AgentSpec> {
    super::harnesses::RUST_HARNESSES
        .iter()
        .filter_map(|harness| {
            Some(preset(
                harness.id,
                harness.name,
                harness.binary,
                harness.acp_args?,
                &format!("Install {} from {}.", harness.name, harness.upstream),
            ))
        })
        .chain(std::iter::once(preset(
            "codex",
            "Codex",
            "cmux-codex-acp",
            &["--mode", "ask"],
            "Install Codex and the Rust adapter from https://github.com/manaflow-ai/cmux-codex-acp.",
        )))
        .collect()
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

/// Resolves `spec.command` to an executable, with a clear error when missing.
pub fn resolve_binary(spec: &AgentSpec) -> Result<PathBuf, AcpError> {
    let direct = Path::new(&spec.command);
    let resolved = if direct.components().count() > 1 {
        std::path::absolute(direct)
            .ok()
            .and_then(|p| super::harnesses::find_harness_binary(p.to_str()?))
    } else {
        super::harnesses::find_harness_binary(&spec.command)
    };
    resolved.ok_or_else(|| AcpError::BinaryNotFound {
        command: spec.command.clone(),
        hint: spec.install_hint.clone(),
    })
}
