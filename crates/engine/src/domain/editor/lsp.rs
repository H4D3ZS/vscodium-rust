use std::collections::HashMap;
use std::io::{Write, BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::thread;
use serde_json::{Value, json};
use tokio::sync::RwLock;

pub type DiagnosticsMap = Arc<RwLock<HashMap<String, Vec<Value>>>>;
pub type PendingRequests = Arc<std::sync::Mutex<HashMap<i32, tokio::sync::oneshot::Sender<Value>>>>;

pub struct LspClient {
    child: Option<Child>,
    writer: Option<Box<dyn Write + Send>>,
    request_id: i32,
    pub diagnostics: DiagnosticsMap,
    pub pending_requests: PendingRequests,
}

impl Default for LspClient {
    fn default() -> Self {
        Self::new()
    }
}

impl LspClient {
    pub fn new() -> Self {
        Self::with_diagnostics(Arc::new(RwLock::new(HashMap::new())))
    }

    /// Create an LspClient that shares the given DiagnosticsMap so callers
    /// can read diagnostics without going through LspClient directly.
    pub fn with_diagnostics(diagnostics: DiagnosticsMap) -> Self {
        Self {
            child: None,
            writer: None,
            request_id: 1,
            diagnostics,
            pending_requests: Arc::new(std::sync::Mutex::new(HashMap::new())),
        }
    }

    /// Start an LSP server process, perform `initialize` handshake, and
    /// spawn a background reader that stores `publishDiagnostics` notifications.

    /// Send `initialized` notification after receiving `initialize` response.
    pub fn send_initialized(&mut self) -> std::io::Result<()> {
        self.send_notification("initialized", json!({}))
    }

    /// Notify the LSP that a file was opened.
    pub fn did_open(&mut self, uri: &str, language_id: &str, version: i32, text: &str) -> std::io::Result<()> {
        self.send_notification("textDocument/didOpen", json!({
            "textDocument": {
                "uri": uri,
                "languageId": language_id,
                "version": version,
                "text": text
            }
        }))
    }

    /// Notify the LSP that a file changed.
    pub fn did_change(&mut self, uri: &str, version: i32, text: &str) -> std::io::Result<()> {
        self.send_notification("textDocument/didChange", json!({
            "textDocument": { "uri": uri, "version": version },
            "contentChanges": [{ "text": text }]
        }))
    }

    /// Notify the LSP that a file was saved.
    pub fn did_save(&mut self, uri: &str) -> std::io::Result<()> {
        self.send_notification("textDocument/didSave", json!({
            "textDocument": { "uri": uri }
        }))
    }

    /// Set the workspace root after LSP is initialized.
    pub fn set_workspace_root(&mut self, root_uri: &str) -> std::io::Result<()> {
        self.sync_workspace_folders(&[(root_uri, "project")], &[])
    }

    /// Multi-root workspace: replace folder list on the LSP client.
    pub fn sync_workspace_folders(
        &mut self,
        folders: &[(&str, &str)],
        removed: &[String],
    ) -> std::io::Result<()> {
        let added: Vec<Value> = folders
            .iter()
            .map(|(uri, name)| json!({ "uri": uri, "name": name }))
            .collect();
        let removed_json: Vec<Value> = removed.iter().map(|u| json!({ "uri": u })).collect();
        self.send_notification(
            "workspace/didChangeWorkspaceFolders",
            json!({ "event": { "added": added, "removed": removed_json } }),
        )
    }

    pub fn send_request(&mut self, id: i32, method: &str, params: Value) -> std::io::Result<()> {
        self.write_message(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }))
    }

    pub fn send_notification(&mut self, method: &str, params: Value) -> std::io::Result<()> {
        self.write_message(json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        }))
    }

    fn write_message(&mut self, msg: Value) -> std::io::Result<()> {
        if let Some(ref mut writer) = self.writer {
            let content = serde_json::to_string(&msg)?;
            let payload = format!("Content-Length: {}\r\n\r\n{}", content.len(), content);
            writer.write_all(payload.as_bytes())?;
            writer.flush()?;
        }
        Ok(())
    }

    /// Send a request and wait for the LSP server response (async, with 3s timeout).
    /// Returns the full JSON message (including `result` or `error` key).
    pub async fn request_with_response(&mut self, method: &str, params: Value) -> Result<Value, String> {
        if self.writer.is_none() {
            return Err("LSP not running".to_string());
        }
        self.request_id += 1;
        let id = self.request_id;

        let (tx, rx) = tokio::sync::oneshot::channel::<Value>();
        {
            let mut map = self.pending_requests.lock().map_err(|e| e.to_string())?;
            map.insert(id, tx);
        }

        self.send_request(id, method, params).map_err(|e| {
            // Clean up pending entry on send failure
            if let Ok(mut map) = self.pending_requests.lock() { map.remove(&id); }
            e.to_string()
        })?;

        match tokio::time::timeout(std::time::Duration::from_millis(3000), rx).await {
            Ok(Ok(msg)) => Ok(msg),
            Ok(Err(_)) => Err("LSP channel dropped".to_string()),
            Err(_) => {
                if let Ok(mut map) = self.pending_requests.lock() { map.remove(&id); }
                Err("LSP request timed out".to_string())
            }
        }
    }

    pub fn stop(&mut self) {
        let _ = self.send_notification("exit", json!({}));
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
        }
        self.writer = None;
    }

    pub fn is_running(&self) -> bool {
        self.child.is_some()
    }
}
