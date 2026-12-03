//! Claude account profiles for the external "Claude Code" ACP agent.
//!
//! The `claude` CLI behind the Zed `claude-code-acp` adapter selects its account
//! from the environment: a signed-in Max/Pro session lives under
//! `CLAUDE_CONFIG_DIR`, and an API key comes from `ANTHROPIC_API_KEY`. A
//! [`ClaudeProfile`] is therefore just a named set of those variables, merged
//! into the agent spawn ([`super::registry::AgentSpec::env`], applied at
//! `client.rs` via `.envs(...)`).
//!
//! No secret is ever written to disk by this module. A [`ProfileAuth::Subscription`]
//! stores only a directory path; a [`ProfileAuth::ApiKeyEnv`] stores the *name*
//! of an environment variable the user already exports, read at spawn time.
//!
//! Profiles are for switching between credentials you legitimately hold (for
//! example a personal Max session and a work API key). [`ProfileStore::auto_switch_on_limit`]
//! is off by default; when on, a turn that fails with a usage-limit error fails
//! over to the next profile that is not currently rate-limited.

use super::registry::{AcpError, AgentSpec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The external agent these profiles apply to (see [`super::external`]).
pub const CLAUDE_CODE_ID: &str = "claude-code";

/// Default time a rate-limited profile is skipped before being retried.
pub const DEFAULT_COOLDOWN: Duration = Duration::from_secs(60 * 60);

/// How a profile authenticates the `claude` CLI. No secret lives in either
/// variant: a path, or the name of an env var the user exports themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProfileAuth {
    /// A separate `CLAUDE_CONFIG_DIR`; each dir holds one signed-in session.
    Subscription { config_dir: PathBuf },
    /// Read the key from this environment variable at spawn and pass it as
    /// `ANTHROPIC_API_KEY`. The key itself is never stored by us.
    ApiKeyEnv { var: String },
}

/// One named Claude account/credential set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaudeProfile {
    pub id: String,
    pub name: String,
    pub auth: ProfileAuth,
    /// Optional `ANTHROPIC_MODEL` override for this profile.
    #[serde(default)]
    pub model: Option<String>,
}

impl ClaudeProfile {
    /// Environment variables to merge into the agent spawn. `host` reads the
    /// user's own environment, so an API key is resolved live and never comes
    /// from anything we persisted.
    pub fn spawn_env(&self, host: impl Fn(&str) -> Option<String>) -> BTreeMap<String, String> {
        let mut env = BTreeMap::new();
        match &self.auth {
            ProfileAuth::Subscription { config_dir } => {
                env.insert("CLAUDE_CONFIG_DIR".into(), config_dir.display().to_string());
            }
            ProfileAuth::ApiKeyEnv { var } => {
                if let Some(key) = host(var) {
                    env.insert("ANTHROPIC_API_KEY".into(), key);
                }
            }
        }
        if let Some(model) = &self.model {
            env.insert("ANTHROPIC_MODEL".into(), model.clone());
        }
        env
    }
}

/// Per-profile bookkeeping. Informational `turns`, plus a cooldown set when the
/// profile last reported a usage limit.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default)]
    pub turns: u32,
    /// When set and still in the future, rotation skips this profile.
    #[serde(default)]
    pub limited_until: Option<SystemTime>,
}

impl Usage {
    fn available_at(&self, now: SystemTime) -> bool {
        self.limited_until.is_none_or(|until| now >= until)
    }
}

/// The persisted set of profiles plus which one is active. Stored as JSON at
/// [`store_path`]; contains no secrets.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileStore {
    #[serde(default)]
    pub profiles: Vec<ClaudeProfile>,
    #[serde(default)]
    pub active: Option<String>,
    /// Fail over to the next un-limited profile on a usage-limit error. Off by
    /// default; only ever switches between credentials the user already holds.
    #[serde(default)]
    pub auto_switch_on_limit: bool,
    #[serde(default)]
    usage: BTreeMap<String, Usage>,
}

/// `<config dir>/vscodium-rust/claude_profiles.json`, beside `acp_agents.json`.
pub fn store_path() -> PathBuf {
    super::registry::config_path().with_file_name("claude_profiles.json")
}

impl ProfileStore {
    /// Loads the store. A missing file is not an error.
    pub fn load(path: &Path) -> Result<Self, AcpError> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|e| AcpError::Config(format!("{}: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(AcpError::Config(format!("{}: {e}", path.display()))),
        }
    }

    /// Writes the store, creating the parent directory if needed.
    pub fn save(&self, path: &Path) -> Result<(), AcpError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| AcpError::Config(e.to_string()))?;
        }
        let text =
            serde_json::to_string_pretty(self).map_err(|e| AcpError::Config(e.to_string()))?;
        std::fs::write(path, text).map_err(|e| AcpError::Config(format!("{}: {e}", path.display())))
    }

    pub fn get(&self, id: &str) -> Option<&ClaudeProfile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    fn available(&self, id: &str, now: SystemTime) -> bool {
        self.usage.get(id).is_none_or(|u| u.available_at(now))
    }

    /// The active profile, but only while it is set and not rate-limited.
    pub fn active_available(&self, now: SystemTime) -> Option<&ClaudeProfile> {
        let id = self.active.as_deref()?;
        self.get(id).filter(|_| self.available(id, now))
    }

    /// Chooses the profile id to spawn with. Keeps the active one while it is
    /// available; otherwise, only when [`Self::auto_switch_on_limit`], moves
    /// `active` to the next available profile. Returns the active id either way
    /// (the caller may still try a limited profile if nothing else is free).
    pub fn resolve_active(&mut self, now: SystemTime) -> Option<String> {
        if let Some(p) = self.active_available(now) {
            return Some(p.id.clone());
        }
        if self.auto_switch_on_limit {
            if let Some(id) = self
                .profiles
                .iter()
                .find(|p| self.available(&p.id, now))
                .map(|p| p.id.clone())
            {
                self.active = Some(id.clone());
                return Some(id);
            }
        }
        self.active.clone()
    }

    /// Merges the active profile's environment into a Claude Code spec. A spec
    /// for any other agent, or an empty store, is left untouched.
    pub fn apply(
        &mut self,
        spec: &mut AgentSpec,
        host: impl Fn(&str) -> Option<String>,
        now: SystemTime,
    ) {
        if spec.id != CLAUDE_CODE_ID {
            return;
        }
        let Some(id) = self.resolve_active(now) else {
            return;
        };
        if let Some(profile) = self.get(&id) {
            for (key, value) in profile.spawn_env(&host) {
                spec.env.insert(key, value);
            }
        }
    }

    /// Records that a turn started on the active profile.
    pub fn note_turn(&mut self) {
        if let Some(id) = self.active.clone() {
            self.usage.entry(id).or_default().turns += 1;
        }
    }

    /// Marks the active profile rate-limited until `now + cooldown`.
    pub fn note_limit(&mut self, now: SystemTime, cooldown: Duration) {
        if let Some(id) = self.active.clone() {
            self.usage.entry(id).or_default().limited_until = Some(now + cooldown);
        }
    }

    /// Sets the active profile (e.g. from a picker). `None` clears it.
    pub fn set_active(&mut self, id: Option<String>) {
        self.active = id;
    }
}

/// Best-effort match for a usage/rate-limit error reported by the agent.
pub fn is_usage_limit(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    m.contains("usage limit")
        || m.contains("rate limit")
        || m.contains("rate_limit")
        || m.contains("429")
        || m.contains("quota")
        || (m.contains("limit") && m.contains("reset"))
}

#[cfg(test)]
#[path = "profiles_tests.rs"]
mod profiles_tests;
