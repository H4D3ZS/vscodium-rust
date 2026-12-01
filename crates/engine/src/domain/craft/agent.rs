//! Picks the coding agent that builds: the built-in local agent (Lemonade) or an ACP agent from
//! our registry. craft-anything's own agent spawning is not used, so permissions, fs and
//! terminal scoping are exactly the ones the ACP chat has.

use crate::domain::acp::builtin::BuiltinBackend;
use crate::domain::acp::registry::{all_agents, config_path};
use crate::domain::acp::{AcpBackend, AgentBackend};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentChoice {
    /// The built-in local agent loop.
    Builtin,
    /// An agent from the ACP registry, by id (`claude-code`, `gemini-cli`, ...).
    Acp(String),
}

impl AgentChoice {
    pub fn label(&self) -> String {
        match self {
            AgentChoice::Builtin => "Built-in (local)".into(),
            AgentChoice::Acp(id) => id.clone(),
        }
    }
}

#[async_trait]
pub trait AgentFactory: Send + Sync {
    /// Everything the user can pick, built-in first.
    fn choices(&self) -> Vec<AgentChoice>;

    /// Starts the agent rooted at `root` (the build's output folder, so its file and terminal
    /// access cannot leave it).
    async fn open(
        &self,
        choice: &AgentChoice,
        root: &Path,
    ) -> Result<Arc<dyn AgentBackend>, String>;
}

/// The real factory, backed by `acp_agents.json` plus the presets.
pub struct RegistryAgents {
    config: PathBuf,
}

impl Default for RegistryAgents {
    fn default() -> Self {
        Self {
            config: config_path(),
        }
    }
}

impl RegistryAgents {
    pub fn with_config(config: PathBuf) -> Self {
        Self { config }
    }
}

#[async_trait]
impl AgentFactory for RegistryAgents {
    fn choices(&self) -> Vec<AgentChoice> {
        let agents = all_agents(&self.config).unwrap_or_default();
        std::iter::once(AgentChoice::Builtin)
            .chain(agents.into_iter().map(|a| AgentChoice::Acp(a.id)))
            .collect()
    }

    async fn open(
        &self,
        choice: &AgentChoice,
        root: &Path,
    ) -> Result<Arc<dyn AgentBackend>, String> {
        match choice {
            AgentChoice::Builtin => {
                let dir = self
                    .config
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_default();
                let backend = BuiltinBackend::new(dir);
                backend.set_workspace(root.to_path_buf()).await;
                Ok(Arc::new(backend))
            }
            AgentChoice::Acp(id) => {
                let agents = all_agents(&self.config).map_err(|e| e.to_string())?;
                let spec = agents
                    .into_iter()
                    .find(|a| &a.id == id)
                    .ok_or_else(|| format!("no ACP agent `{id}` in the registry"))?;
                let backend = AcpBackend::spawn(&spec, root.to_path_buf())
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(Arc::new(backend))
            }
        }
    }
}
