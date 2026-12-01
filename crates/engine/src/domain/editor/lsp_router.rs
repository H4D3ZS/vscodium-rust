//! Multi-LSP router — per-file server resolution and client pool.

use crate::lsp::{DiagnosticsMap, LspClient};
use crate::lsp_bundle::{self, BundledLspId};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

pub struct LspRouter {
    clients: HashMap<String, Arc<tokio::sync::Mutex<LspClient>>>,
    document_servers: HashMap<String, String>,
    active_server_id: Option<String>,
    diagnostics: DiagnosticsMap,
    workspace_root_uri: Option<String>,
}

#[derive(Debug, Clone)]
pub struct WorkspaceCandidate {
    pub id: String,
    pub label: String,
    pub stacks: Vec<String>,
    pub score: u8,
    pub reason: String,
    pub source: String,
}

impl LspRouter {
    pub fn new(diagnostics: DiagnosticsMap) -> Self {
        Self {
            clients: HashMap::new(),
            document_servers: HashMap::new(),
            active_server_id: None,
            diagnostics,
            workspace_root_uri: None,
        }
    }

    pub fn active_server_id(&self) -> Option<&str> {
        self.active_server_id.as_deref()
    }

    pub async fn running_server_ids(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (id, client) in &self.clients {
            if client.lock().await.is_running() {
                out.push(id.clone());
            }
        }
        out
    }

    pub async fn client_for_uri(&self, uri: &str) -> Option<Arc<tokio::sync::Mutex<LspClient>>> {
        if let Some(id) = self.document_servers.get(uri) {
            return self.clients.get(id).cloned();
        }
        self.active_server_id
            .as_ref()
            .and_then(|id| self.clients.get(id))
            .cloned()
    }

    pub async fn did_open(
        &mut self,
        uri: &str,
        language_id: &str,
        version: i32,
        text: &str,
    ) -> Result<(), String> {
        if let Some(client) = self.client_for_uri(uri).await {
            client
                .lock()
                .await
                .did_open(uri, language_id, version, text)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub async fn did_change(&mut self, uri: &str, version: i32, text: &str) -> Result<(), String> {
        if let Some(client) = self.client_for_uri(uri).await {
            client
                .lock()
                .await
                .did_change(uri, version, text)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub async fn did_save(&mut self, uri: &str) -> Result<(), String> {
        if let Some(client) = self.client_for_uri(uri).await {
            client
                .lock()
                .await
                .did_save(uri)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub async fn set_workspace(&mut self, root_uri: &str) -> Result<(), String> {
        self.workspace_root_uri = Some(root_uri.to_string());
        for client in self.clients.values() {
            client
                .lock()
                .await
                .set_workspace_root(root_uri)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub async fn change_workspace_folders(
        &mut self,
        folders: Vec<(String, String)>,
        removed: &[String],
    ) -> Result<(), String> {
        let refs: Vec<(&str, &str)> = folders
            .iter()
            .map(|(u, n)| (u.as_str(), n.as_str()))
            .collect();
        for client in self.clients.values() {
            if client.lock().await.is_running() {
                client
                    .lock()
                    .await
                    .sync_workspace_folders(&refs, removed)
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    pub async fn request_with_response(
        &mut self,
        uri: &str,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let client = self
            .client_for_uri(uri)
            .await
            .ok_or_else(|| "No LSP client for this document".to_string())?;
        let mut guard = client.lock().await;
        guard.request_with_response(method, params).await
    }

    pub async fn is_any_running(&self) -> bool {
        for client in self.clients.values() {
            if client.lock().await.is_running() {
                return true;
            }
        }
        false
    }

    pub async fn stop_all(&mut self) {
        for client in self.clients.values() {
            client.lock().await.stop();
        }
        self.clients.clear();
        self.document_servers.clear();
        self.active_server_id = None;
    }

    pub async fn stop_server(&mut self, server_id: &str) {
        if let Some(client) = self.clients.remove(server_id) {
            client.lock().await.stop();
        }
        self.document_servers.retain(|_, id| id != server_id);
        if self.active_server_id.as_deref() == Some(server_id) {
            self.active_server_id = self.document_servers.values().next().cloned();
        }
    }

    pub fn pool_status(&self) -> Value {
        json!({
            "active": self.active_server_id,
            "documents": self.document_servers.len(),
            "clients": self.clients.len(),
        })
    }
}

/// Launch command for a file extension: the native Rust servers (JSON, YAML) are the
/// defaults, everything else comes from the bundled / downloaded set.
pub fn launch_for_extension(
    ext: &str,
    config_dir: &Path,
    workspace_root: Option<&Path>,
) -> Option<lsp_bundle::ResolvedLaunch> {
    if let Some(native) = crate::lsp_native::native_for_extension(ext) {
        return crate::lsp_native::resolve_launch(native, config_dir);
    }
    lsp_bundle::resolve_launch(bundled_id_for_extension(ext)?, config_dir, workspace_root)
}

pub fn bundled_id_for_extension(ext: &str) -> Option<BundledLspId> {
    match ext.to_lowercase().as_str() {
        "rs" => Some(BundledLspId::RustAnalyzer),
        "ts" | "tsx" | "mts" | "cts" => Some(BundledLspId::TypeScript),
        "js" | "jsx" | "mjs" | "cjs" => Some(BundledLspId::TypeScript),
        "py" | "pyi" => Some(BundledLspId::Python),
        "go" => Some(BundledLspId::Go),
        "kt" | "kts" => Some(BundledLspId::Kotlin),
        "java" => Some(BundledLspId::Java),
        "dart" => Some(BundledLspId::Dart),
        "swift" => Some(BundledLspId::Swift),
        "c" | "cpp" | "cc" | "cxx" | "h" | "hpp" | "hxx" => Some(BundledLspId::Cpp),
        "cs" => Some(BundledLspId::CSharp),
        "rb" => Some(BundledLspId::Ruby),
        "php" => Some(BundledLspId::Php),
        "lua" => Some(BundledLspId::Lua),
        "zig" => Some(BundledLspId::Zig),
        "sh" | "bash" | "zsh" => Some(BundledLspId::Bash),
        "html" | "htm" => Some(BundledLspId::Html),
        "css" | "scss" | "less" => Some(BundledLspId::Css),
        "ex" | "exs" => Some(BundledLspId::Elixir),
        "r" => Some(BundledLspId::R),
        _ => None,
    }
}

pub fn all_workspace_candidates(root: &Path, _config_dir: &Path) -> Vec<WorkspaceCandidate> {
    let mut out: Vec<WorkspaceCandidate> = lsp_bundle::workspace_lsp_candidates(root)
        .into_iter()
        .map(|(id, score, reason)| WorkspaceCandidate {
            id: id.as_str().to_string(),
            label: id.label().to_string(),
            stacks: id.stacks().iter().map(|s| s.to_string()).collect(),
            score,
            reason: reason.to_string(),
            source: "bundled".into(),
        })
        .collect();

    out.extend(
        crate::lsp_native::workspace_candidates(root)
            .into_iter()
            .map(|(id, score, reason)| WorkspaceCandidate {
                id: id.as_str().to_string(),
                label: id.label().to_string(),
                stacks: id.stacks().iter().map(|s| s.to_string()).collect(),
                score,
                reason: reason.to_string(),
                source: "native".into(),
            }),
    );
    out.sort_by_key(|a| std::cmp::Reverse(a.score));
    out.dedup_by(|a, b| a.id == b.id);
    out
}

#[cfg(test)]
mod native_web_tests {
    use super::*;

    #[test]
    fn web_files_use_native_servers_by_default() {
        for ext in ["html", "HTM"] {
            assert_eq!(bundled_id_for_extension(ext), Some(BundledLspId::Html));
        }
        for ext in ["css", "scss", "less"] {
            assert_eq!(bundled_id_for_extension(ext), Some(BundledLspId::Css));
        }
        // JSON/JSONC are served by the native vscodium-json-ls (lsp_native), not a bundled id.
        assert_eq!(bundled_id_for_extension("json"), None);
    }

    #[test]
    fn native_ids_round_trip_and_need_no_args() {
        let id = lsp_bundle::bundled_id_from_str("vscodium-css-ls").unwrap();
        assert_eq!(id, BundledLspId::Css);
        assert_eq!(id.path_fallbacks(), &["vscodium-css-ls"]);
        assert_eq!(
            lsp_bundle::bundled_id_from_str("vscodium-html-ls"),
            Some(BundledLspId::Html)
        );
    }
}
