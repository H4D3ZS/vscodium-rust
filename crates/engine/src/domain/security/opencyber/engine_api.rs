//! What a UI shell needs from the engine: the agent's own MCP registry.

use super::guard::ScopeGuard;
use super::preset::SERVER_NAME;
use crate::ai_engine::Sentient;

impl Sentient {
    /// Spawns the enabled servers from `mcp_servers.json`.
    pub async fn init_mcp_servers(&self) -> anyhow::Result<()> {
        self.mcp_registry.initialize_servers().await
    }

    /// The guard the agent's tool calls go through.
    pub fn opencyber_guard(&self) -> &ScopeGuard {
        &self.mcp_registry.guard
    }

    /// Persists the preset's enabled flag and connects or disconnects it.
    pub async fn set_opencyber_enabled(&self, enabled: bool) -> anyhow::Result<()> {
        self.mcp_registry
            .set_server_enabled(SERVER_NAME, enabled)
            .await
    }

    /// `(enabled in config, connected)`.
    pub async fn opencyber_server_state(&self) -> (bool, bool) {
        self.mcp_registry.server_state(SERVER_NAME).await
    }
}
