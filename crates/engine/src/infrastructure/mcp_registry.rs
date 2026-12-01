use crate::domain::security::bug_bounty::{policy::BugBountyPolicy, preset as bounty_preset};
use crate::domain::security::opencyber::{docker, guard::ScopeGuard, preset};
use crate::domain::security::scope::Guard;
use crate::mcp_client::McpClient;
use anyhow::Result;
use tracing::instrument;

use serde_json::Value;
use std::sync::Arc;
use tokio::sync::RwLock;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum McpServerConfig {
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: std::collections::HashMap<String, String>,
        /// Optional working directory. Matches Cursor's mcp.json field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        /// When false, the server stays in `mcp.json` but is not spawned.
        /// Lets users keep configured servers around without paying their
        /// startup cost or exposing their tools to the agent.
        #[serde(default = "default_enabled")]
        enabled: bool,
    },
    Http {
        #[serde(rename = "type")]
        server_type: String, // "http"
        #[serde(rename = "serverUrl")]
        server_url: String,
        #[serde(default = "default_enabled")]
        enabled: bool,
    },
}

fn default_enabled() -> bool { true }

impl McpServerConfig {
    pub fn enabled(&self) -> bool {
        match self {
            McpServerConfig::Stdio { enabled, .. } => *enabled,
            McpServerConfig::Http  { enabled, .. } => *enabled,
        }
    }

    pub fn set_enabled(&mut self, value: bool) {
        match self {
            McpServerConfig::Stdio { enabled, .. } => *enabled = value,
            McpServerConfig::Http  { enabled, .. } => *enabled = value,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct McpConfig {
    #[serde(rename = "mcpServers")]
    pub mcp_servers: std::collections::HashMap<String, McpServerConfig>,
}

pub struct McpRegistry {
    servers: Arc<RwLock<std::collections::HashMap<String, Arc<McpClient>>>>,
    config: Arc<RwLock<McpConfig>>,
    config_path: std::path::PathBuf,
    /// Authorization gate for OpenCyber tool calls.
    pub guard: ScopeGuard,
}

impl McpRegistry {
    pub fn new(config_path: std::path::PathBuf) -> Self {
        let mut config = if config_path.exists() {
            let content = std::fs::read_to_string(&config_path).unwrap_or_default();
            serde_json::from_str(&content).unwrap_or(McpConfig {
                mcp_servers: std::collections::HashMap::new(),
            })
        } else {
            McpConfig {
                mcp_servers: std::collections::HashMap::new(),
            }
        };

        // Built-in preset, disabled; a user's own entry of that name wins.
        config
            .mcp_servers
            .entry(preset::SERVER_NAME.to_string())
            .or_insert_with(preset::preset);
        config
            .mcp_servers
            .entry(bounty_preset::SERVER_NAME.to_string())
            .or_insert_with(bounty_preset::preset);

        Self {
            guard: ScopeGuard::default(),
            servers: Arc::new(RwLock::new(std::collections::HashMap::new())),
            config: Arc::new(RwLock::new(config)),
            config_path,
        }
    }

    pub async fn initialize_servers(&self) -> Result<()> {
        let config = self.config.read().await.clone();
        for (name, server_config) in config.mcp_servers {
            if !server_config.enabled() {
                println!("[MCP] Skipping disabled server '{}'", name);
                continue;
            }
            if let Err(e) = self.add_server_internal(&name, server_config).await {
                eprintln!("Failed to initialize MCP server {}: {}", name, e);
            }
        }
        Ok(())
    }

    async fn add_server_internal(&self, name: &str, config: McpServerConfig) -> Result<McpServerConfig> {
        if !config.enabled() {
            return Ok(config);
        }
        let config_dir = self
            .config_path
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .to_path_buf();
        let prepared = crate::mcp_resolver::prepare_server_config(&config, &config_dir)?;
        let client = match &prepared {
            McpServerConfig::Stdio {
                command,
                args,
                env,
                cwd,
                ..
            } => {
                let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
                let cwd_path = cwd.as_deref().map(std::path::Path::new);
                // GUI launches often lack Docker's directory on PATH.
                let docker_path = (command == "docker")
                    .then(docker::docker_binary)
                    .flatten()
                    .map(|p| p.to_string_lossy().into_owned());
                let program = docker_path.as_deref().unwrap_or(command);
                McpClient::spawn_with_env(program, args_refs, env, cwd_path).await
                    .map_err(|e| {
                        anyhow::anyhow!(
                            "MCP server '{name}' failed to start ({command}): {e}. \
                             Check Manage → Refresh after fixing GHIDRA_INSTALL_DIR / PATH."
                        )
                    })?
            }
            McpServerConfig::Http { server_url, .. } => McpClient::connect_http(server_url.clone())?,
        };

        client
            .list_all_tools()
            .await
            .map_err(|e| anyhow::anyhow!("MCP server '{name}' started but tools/list failed: {e}"))?;

        let mut servers = self.servers.write().await;
        servers.insert(name.to_string(), client);
        Ok(prepared)
    }

    /// Toggle a server on or off. When toggling off, the running client
    /// (if any) is dropped; when toggling on, the server is spawned with
    /// its currently-persisted command/args/env.
    pub async fn set_server_enabled(&self, name: &str, enabled: bool) -> Result<()> {
        let snapshot = {
            let mut cfg = self.config.write().await;
            let entry = cfg
                .mcp_servers
                .get_mut(name)
                .ok_or_else(|| anyhow::anyhow!("Unknown MCP server: {}", name))?;
            entry.set_enabled(enabled);
            let snap = entry.clone();
            let content = serde_json::to_string_pretty(&*cfg)?;
            self.ensure_config_file()?;
            std::fs::write(&self.config_path, content)?;
            snap
        };

        if enabled {
            self.add_server_internal(name, snapshot).await?;
        } else {
            let mut servers = self.servers.write().await;
            servers.remove(name);
        }
        Ok(())
    }

    /// Connected servers, without holding the lock across slow requests.
    async fn connected(&self) -> Vec<(String, Arc<McpClient>)> {
        let servers = self.servers.read().await;
        servers.iter().map(|(n, c)| (n.clone(), c.clone())).collect()
    }

    /// `(enabled in config, connected)` for one server.
    pub async fn server_state(&self, name: &str) -> (bool, bool) {
        let enabled = self.config.read().await.mcp_servers.get(name).is_some_and(|c| c.enabled());
        (enabled, self.servers.read().await.contains_key(name))
    }

    /// Tools in the `{name, description, parameters}` shape model providers take.
    #[instrument(skip(self))]
    pub async fn list_tools(&self) -> Result<Vec<Value>> {
        let mut all_tools = Vec::new();

        for (name, server) in self.connected().await {
            if let Ok(tools) = server.list_all_tools().await {
                // Add server name to each tool for disambiguation if needed
                for tool in tools {
                    all_tools.push(serde_json::json!({
                        "name": tool["name"],
                        "description": tool["description"].as_str().unwrap_or_default(),
                        "parameters": tool.get("inputSchema").cloned()
                            .unwrap_or_else(|| serde_json::json!({"type": "object"})),
                        "server_name": name,
                    }));
                }
            }
        }

        Ok(all_tools)
    }

    /// `workspace` is the open project; OpenCyber calls are refused without it.
    #[instrument(skip(self, arguments))]
    pub async fn call_tool(
        &self,
        name: &str,
        arguments: Value,
        workspace: Option<&std::path::Path>,
    ) -> Result<Value> {
        for (server_name, server) in self.connected().await {
            let Ok(tools) = server.list_all_tools().await else { continue };
            if !tools.iter().any(|t| t["name"].as_str() == Some(name)) {
                continue;
            }
            let guarded = preset::advertises_opencyber(&tools)
                || self.config.read().await.mcp_servers.get(&server_name)
                    .is_some_and(|c| preset::is_opencyber_config(&server_name, c));
            if guarded {
                let send = |cleared| async move { server.call_tool(name, cleared).await };
                return self.guard.run(workspace, name, arguments, send).await;
            }
            let bounty = bounty_preset::advertises_bug_bounty(&tools)
                || self.config.read().await.mcp_servers.get(&server_name)
                    .is_some_and(|c| bounty_preset::is_bug_bounty_config(&server_name, c));
            if bounty {
                let send = |cleared| async move { server.call_tool(name, cleared).await };
                return Guard::run(&self.guard, &BugBountyPolicy, workspace, name, arguments, send).await;
            }
            return server.call_tool(name, arguments).await;
        }

        Err(anyhow::anyhow!("Tool not found: {}", name))
    }
    pub async fn list_servers(&self) -> Vec<Value> {
        let config = self.config.read().await;
        config
            .mcp_servers
            .iter()
            .map(|(name, cfg)| {
                serde_json::json!({
                    "name": name,
                    "config": cfg
                })
            })
            .collect()
    }

    pub async fn add_server(&self, name: String, config: McpServerConfig) -> Result<()> {
        let prepared = self.add_server_internal(&name, config).await?;

        let mut cfg = self.config.write().await;
        cfg.mcp_servers.insert(name, prepared);

        let content = serde_json::to_string_pretty(&*cfg)?;
        if let Some(parent) = self.config_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&self.config_path, content)?;

        Ok(())
    }

    pub async fn remove_server(&self, name: &str) -> Result<()> {
        let mut servers = self.servers.write().await;
        servers.remove(name);

        let mut cfg = self.config.write().await;
        cfg.mcp_servers.remove(name);

        let content = serde_json::to_string_pretty(&*cfg)?;
        if let Some(parent) = self.config_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&self.config_path, content)?;

        Ok(())
    }

    pub async fn list_servers_status(&self) -> Vec<Value> {
        let servers = self.servers.read().await;
        let mut status_list = Vec::new();
        for name in servers.keys() {
            status_list.push(serde_json::json!({
                "name": name,
                "status": "connected"
            }));
        }
        status_list
    }

    pub fn config_path(&self) -> &std::path::Path {
        &self.config_path
    }

    fn default_config_text() -> String {
        serde_json::to_string_pretty(&McpConfig {
            mcp_servers: std::collections::HashMap::new(),
        })
        .unwrap_or_else(|_| "{\n  \"mcpServers\": {}\n}".to_string())
    }

    fn ensure_config_file(&self) -> Result<()> {
        if let Some(parent) = self.config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if !self.config_path.exists() {
            std::fs::write(&self.config_path, Self::default_config_text())?;
        }
        Ok(())
    }

    /// Read on-disk MCP config for the raw editor (Antigravity: View raw config).
    pub fn read_config_text(&self) -> Result<String> {
        self.ensure_config_file()?;
        let content = std::fs::read_to_string(&self.config_path)?;
        if content.trim().is_empty() {
            return Ok(Self::default_config_text());
        }
        Ok(content)
    }

    /// Parse, persist, and reload running MCP clients from edited JSON.
    pub async fn write_config_text(&self, text: &str) -> Result<()> {
        let parsed: McpConfig = serde_json::from_str(text)
            .map_err(|e| anyhow::anyhow!("Invalid MCP JSON: {}", e))?;
        self.ensure_config_file()?;
        let pretty = serde_json::to_string_pretty(&parsed)?;
        std::fs::write(&self.config_path, &pretty)?;

        {
            let mut servers = self.servers.write().await;
            servers.clear();
        }
        {
            let mut cfg = self.config.write().await;
            *cfg = parsed;
        }
        self.initialize_servers().await?;
        Ok(())
    }

    /// Merge workspace MCP configs: `.cursor/mcp.json`, `.kiro/settings/mcp.json`.
    pub async fn merge_workspace_config(&self, root: &std::path::Path) -> Result<()> {
        let paths = crate::workspace_compat::workspace_mcp_paths(root);
        let mut merged = false;
        for path in paths {
            let Some(ws) = crate::workspace_compat::load_mcp_from_path(&path) else {
                continue;
            };
            let Some(obj) = ws.get("mcpServers").and_then(|v| v.as_object()) else {
                continue;
            };
            {
                let mut cfg = self.config.write().await;
                for (name, val) in obj {
                    if cfg.mcp_servers.contains_key(name) {
                        continue;
                    }
                    if let Ok(server_cfg) = serde_json::from_value::<McpServerConfig>(val.clone()) {
                        cfg.mcp_servers.insert(name.clone(), server_cfg);
                        merged = true;
                    }
                }
            }
        }
        if merged {
            let cfg = self.config.read().await;
            let content = serde_json::to_string_pretty(&*cfg)?;
            drop(cfg);
            self.ensure_config_file()?;
            std::fs::write(&self.config_path, content)?;
            self.initialize_servers().await?;
        }
        Ok(())
    }
}
