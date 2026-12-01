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

    /// Enables or disables any guarded harness's MCP preset by name.
    pub async fn set_harness_enabled(&self, server: &str, enabled: bool) -> anyhow::Result<()> {
        self.mcp_registry.set_server_enabled(server, enabled).await
    }

    /// `(enabled in config, connected)` for any MCP server by name.
    pub async fn harness_server_state(&self, server: &str) -> (bool, bool) {
        self.mcp_registry.server_state(server).await
    }

    /// Workspace-declared MCP servers still waiting for the user's approval.
    pub fn pending_workspace_mcp(&self) -> Vec<crate::mcp_registry::PendingMcpServer> {
        self.mcp_registry.pending_workspace_servers()
    }

    /// The user approved this exact entry (`hash` as shown); start it.
    pub async fn approve_workspace_mcp(&self, name: &str, hash: &str) -> anyhow::Result<()> {
        self.mcp_registry.approve_workspace_server(name, hash).await
    }

    /// `(enabled in config, connected)`.
    pub async fn opencyber_server_state(&self) -> (bool, bool) {
        self.mcp_registry.server_state(SERVER_NAME).await
    }
}
