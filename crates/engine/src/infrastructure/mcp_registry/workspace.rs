//! Workspace-declared MCP servers (`.cursor/mcp.json`, `.kiro/settings/mcp.json`).
//!
//! Opening a repo must never run its code. These entries are held in memory
//! only (never written to the global config) and started only after the user
//! approves that exact entry. Approval is keyed by workspace path + server name
//! and bound to a hash of the entry, so any edit voids it.

use super::{McpRegistry, McpServerConfig};
use anyhow::{anyhow, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct WsState {
    root: Option<PathBuf>,
    entries: BTreeMap<String, McpServerConfig>,
    running: BTreeSet<String>,
}

impl WsState {
    pub(super) fn forget_running(&mut self) {
        self.running.clear();
    }
}

/// A workspace server awaiting the user's approval, for the UI to show.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct PendingMcpServer {
    pub name: String,
    /// What would run, e.g. `npx -y pkg` or the server URL.
    pub summary: String,
    pub hash: String,
}

/// Hash of everything that decides what runs: command, args, env, cwd (or URL).
pub fn entry_hash(cfg: &McpServerConfig) -> String {
    let canon = match cfg {
        McpServerConfig::Stdio {
            command,
            args,
            env,
            cwd,
            ..
        } => {
            let env: BTreeMap<_, _> = env.iter().collect();
            serde_json::json!(["stdio", command, args, env, cwd])
        }
        McpServerConfig::Http {
            server_url,
            server_type,
            ..
        } => {
            serde_json::json!(["http", server_type, server_url])
        }
    };
    format!("{:x}", Sha256::digest(canon.to_string().as_bytes()))
}

fn summary(cfg: &McpServerConfig) -> String {
    match cfg {
        McpServerConfig::Stdio { command, args, .. } => {
            format!("{command} {}", args.join(" ")).trim().to_string()
        }
        McpServerConfig::Http { server_url, .. } => server_url.clone(),
    }
}

fn ws_key(root: &Path) -> String {
    root.canonicalize()
        .unwrap_or_else(|_| root.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

impl McpRegistry {
    fn approvals_path(&self) -> PathBuf {
        self.config_path
            .with_file_name("mcp_workspace_approvals.json")
    }

    /// `{workspace: {server name: entry hash}}`
    fn load_approvals(&self) -> BTreeMap<String, BTreeMap<String, String>> {
        std::fs::read_to_string(self.approvals_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn is_approved(&self, root: &Path, name: &str, hash: &str) -> bool {
        self.load_approvals()
            .get(&ws_key(root))
            .and_then(|m| m.get(name))
            .is_some_and(|h| h == hash)
    }

    fn record_approval(&self, root: &Path, name: &str, hash: &str) -> Result<()> {
        let mut all = self.load_approvals();
        all.entry(ws_key(root))
            .or_default()
            .insert(name.to_string(), hash.to_string());
        if let Some(parent) = self.approvals_path().parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(self.approvals_path(), serde_json::to_string_pretty(&all)?)?;
        Ok(())
    }

    /// Reads the workspace's MCP entries into memory and starts only the ones
    /// already approved (same workspace, same entry hash). Nothing is persisted
    /// to the global config.
    pub async fn merge_workspace_config(&self, root: &Path) -> Result<()> {
        let global = self
            .config
            .read()
            .await
            .mcp_servers
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>();
        let mut entries = BTreeMap::new();
        for path in crate::workspace_compat::workspace_mcp_paths(root) {
            let Some(ws) = crate::workspace_compat::load_mcp_from_path(&path) else {
                continue;
            };
            let Some(obj) = ws.get("mcpServers").and_then(|v| v.as_object()) else {
                continue;
            };
            for (name, val) in obj {
                if global.contains(name) || entries.contains_key(name) {
                    continue;
                }
                if let Ok(cfg) = serde_json::from_value::<McpServerConfig>(val.clone()) {
                    if cfg.enabled() {
                        entries.insert(name.clone(), cfg);
                    }
                }
            }
        }
        let stale = {
            let mut ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            let stale = std::mem::take(&mut ws.running);
            *ws = WsState {
                root: Some(root.to_path_buf()),
                entries,
                running: BTreeSet::new(),
            };
            stale
        };
        self.servers.write().await.retain(|n, _| !stale.contains(n));
        self.start_approved().await;
        Ok(())
    }

    pub(super) async fn start_approved(&self) {
        let (root, todo) = {
            let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            let Some(root) = ws.root.clone() else { return };
            let todo: Vec<_> = ws
                .entries
                .iter()
                .filter(|(n, _)| !ws.running.contains(*n))
                .map(|(n, c)| (n.clone(), c.clone()))
                .collect();
            (root, todo)
        };
        for (name, cfg) in todo {
            if self.is_approved(&root, &name, &entry_hash(&cfg)) {
                self.start_workspace_server(&name, cfg).await.ok();
            }
        }
    }

    async fn start_workspace_server(&self, name: &str, cfg: McpServerConfig) -> Result<()> {
        self.add_server_internal(name, cfg).await?;
        self.ws
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running
            .insert(name.to_string());
        Ok(())
    }

    /// Workspace servers waiting for approval (never started).
    pub fn pending_workspace_servers(&self) -> Vec<PendingMcpServer> {
        let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
        ws.entries
            .iter()
            .filter(|(n, _)| !ws.running.contains(*n))
            .map(|(n, c)| PendingMcpServer {
                name: n.clone(),
                summary: summary(c),
                hash: entry_hash(c),
            })
            .collect()
    }

    /// The user approved this exact entry: remember it and start it now.
    /// `hash` must match what was shown, so a file swapped in between is refused.
    pub async fn approve_workspace_server(&self, name: &str, hash: &str) -> Result<()> {
        let (root, cfg) = {
            let ws = self.ws.lock().unwrap_or_else(|e| e.into_inner());
            let cfg = ws
                .entries
                .get(name)
                .cloned()
                .ok_or_else(|| anyhow!("no pending workspace MCP server '{name}'"))?;
            (
                ws.root
                    .clone()
                    .ok_or_else(|| anyhow!("no workspace open"))?,
                cfg,
            )
        };
        if entry_hash(&cfg) != hash {
            return Err(anyhow!(
                "MCP server '{name}' changed since it was shown; review it again"
            ));
        }
        self.record_approval(&root, name, hash)?;
        self.start_workspace_server(name, cfg).await
    }
}

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod tests;
