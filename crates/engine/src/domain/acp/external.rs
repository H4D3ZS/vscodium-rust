//! Opt-in agents the user installs themselves. They are not bundled, vendored
//! or submoduled, are OFF until listed under `"opt_in"` in `acp_agents.json`,
//! and run outside our MCP scope guard.
//!
//! ```json
//! { "opt_in": ["cyberstrike"] }
//! ```

use super::registry::{AcpError, AgentSpec};
use std::path::Path;

/// Shown next to every external agent that can act on targets.
pub const SCOPE_WARNING: &str = "Scope is NOT enforced for external agents: their own tools \
    reach targets without passing our scope guard. Only terminal commands that name a URL or IP \
    outside the engagement are blocked (best effort). Every permission prompt goes to you.";

pub struct ExternalAgent {
    pub spec: AgentSpec,
    pub license: &'static str,
    pub notice: &'static str,
}

/// CyberStrike (github.com/CyberStrikeus/CyberStrike), an opencode fork.
/// `packages/cyberstrike/src/acp/` documents `cyberstrike acp` (JSON-RPC over
/// stdio); its README says its own client side auto-approves, ours never does.
pub fn catalog() -> Vec<ExternalAgent> {
    vec![
        // Anthropic Claude Code, driven through the Zed-maintained ACP adapter
        // (`claude-code-acp`, which speaks JSON-RPC over stdio). Proprietary and
        // installed by the user; it uses their own Claude auth (Max / API key).
        ExternalAgent {
            spec: AgentSpec {
                id: "claude-code".into(),
                name: "Claude Code".into(),
                command: "claude-code-acp".into(),
                args: vec![],
                env: Default::default(),
                install_hint: Some(
                    "Install the ACP adapter: `npm i -g @zed-industries/claude-code-acp`, then sign \
                     in once with the `claude` CLI (uses your Claude Max / API auth)."
                        .into(),
                ),
            },
            license: "Proprietary (Anthropic)",
            notice: "Anthropic Claude Code via the Zed ACP adapter; external, installed by you",
        },
        ExternalAgent {
            spec: AgentSpec {
                id: "cyberstrike".into(),
                name: "CyberStrike".into(),
                command: "cyberstrike".into(),
                args: vec!["acp".into()],
                env: Default::default(),
                install_hint: Some(
                    "Install it yourself: `npm i -g @cyberstrike-io/cyberstrike` (AGPL-3.0, not bundled)."
                        .into(),
                ),
            },
            license: "AGPL-3.0-only",
            notice: "AGPL, external, installed by you",
        },
    ]
}

fn read_config(path: &Path) -> Result<serde_json::Value, AcpError> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| AcpError::Config(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::json!({})),
        Err(e) => Err(AcpError::Config(format!("{}: {e}", path.display()))),
    }
}

/// Ids listed under `"opt_in"`. A missing file means none.
pub fn opted_in(config: &Path) -> Vec<String> {
    let value = read_config(config).unwrap_or_default();
    let ids = value["opt_in"].as_array().cloned().unwrap_or_default();
    ids.iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
}

/// Turns an external agent on or off, keeping the rest of the file as is.
pub fn set_opted_in(config: &Path, id: &str, on: bool) -> Result<(), AcpError> {
    if !catalog().iter().any(|a| a.spec.id == id) {
        return Err(AcpError::Config(format!("`{id}` is not an external agent")));
    }
    let mut value = read_config(config)?;
    let mut ids = opted_in(config);
    ids.retain(|i| i != id);
    if on {
        ids.push(id.to_string());
    }
    value["opt_in"] = serde_json::json!(ids);
    if let Some(parent) = config.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AcpError::Config(e.to_string()))?;
    }
    let text = serde_json::to_string_pretty(&value).map_err(|e| AcpError::Config(e.to_string()))?;
    std::fs::write(config, text).map_err(|e| AcpError::Config(format!("{}: {e}", config.display())))
}
