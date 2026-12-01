// Pure Rust Language Server Protocol (LSP) Client.
// Communicates with language servers (rust-analyzer, pyright, etc.) over JSON-RPC stdin/stdout.

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::Duration;

use crate::domain::shell::editor_engine::completion::{CompletionItem, CompletionKind};
use crate::domain::shell::editor_engine::decorations::{DiagnosticMarker, DiagnosticSeverity};
use crate::domain::shell::editor_engine::vsx::languages::{DefinitionLocation, HoverInfo};

pub struct NativeLspClient {
    pub command: String,
    process: Option<Child>,
    stdin_writer: Arc<Mutex<Option<Box<dyn Write + Send>>>>,
    request_counter: AtomicI64,
    pending_requests: Arc<Mutex<HashMap<i64, std::sync::mpsc::Sender<Value>>>>,
    diagnostics: Arc<RwLock<HashMap<PathBuf, Vec<DiagnosticMarker>>>>,
    /// Set once the `initialize` / `initialized` handshake has completed.
    ready: Arc<AtomicBool>,
    /// Notifications (didOpen / didChange) issued before the handshake finished.
    /// Flushed in order the moment the server is ready; the lock also orders
    /// the ready flip against late senders so nothing is reordered or lost.
    queued: Arc<Mutex<Vec<Value>>>,
    /// Open documents: path -> (last version sent, hash of last text sent).
    /// The server owns no copy until `didOpen`, and a second `didOpen` for the
    /// same URI is a protocol error, so this makes both calls idempotent.
    docs: Mutex<HashMap<PathBuf, (i32, u64)>>,
    /// Set when the server sent `workspace/diagnostic/refresh`: pulled
    /// diagnostics are stale and should be re-requested.
    refresh_requested: Arc<AtomicBool>,
    label: String,
}

/// LSP `Diagnostic[]` -> markers. Shared by push (`publishDiagnostics`) and pull
/// (`textDocument/diagnostic`) so both report identically.
fn parse_diagnostics(items: &[Value], fallback_source: &str) -> Vec<DiagnosticMarker> {
    items
        .iter()
        .map(|d| {
            let severity = match d.get("severity").and_then(Value::as_i64) {
                Some(1) => DiagnosticSeverity::Error,
                Some(2) => DiagnosticSeverity::Warning,
                Some(3) => DiagnosticSeverity::Information,
                _ => DiagnosticSeverity::Hint,
            };
            let pos = |side: &str, field: &str| {
                d.pointer(&format!("/range/{side}/{field}"))
                    .and_then(Value::as_u64)
                    .map(|n| n as usize)
            };
            let row = pos("start", "line").unwrap_or(0);
            let col = pos("start", "character").unwrap_or(0);
            let end_char = pos("end", "character").unwrap_or(col + 1);
            DiagnosticMarker {
                row,
                start_col: col,
                end_col: end_char.max(col + 1),
                message: d.get("message").and_then(Value::as_str).unwrap_or("").to_string(),
                severity,
                source: d
                    .get("source")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(fallback_source)
                    .to_string(),
            }
        })
        .collect()
}

fn text_hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

type SharedWriter = Arc<Mutex<Option<Box<dyn Write + Send>>>>;

fn write_frame_to(writer: &SharedWriter, msg: &Value) -> Result<()> {
    let content = serde_json::to_string(msg)?;
    let frame = format!("Content-Length: {}\r\n\r\n{}", content.len(), content);
    let mut lock = writer.lock().map_err(|_| anyhow!("LSP writer poisoned"))?;
    let w = lock
        .as_mut()
        .ok_or_else(|| anyhow!("LSP server stdin not available"))?;
    w.write_all(frame.as_bytes())?;
    w.flush()?;
    Ok(())
}

/// Reply for a request the *server* sent us. Servers block on these (rust-analyzer
/// waits on `workDoneProgress/create` and `workspace/configuration`), so every one
/// must be answered; unknown methods get a null result.
fn reply_to_server_request(msg: &Value) -> Value {
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let result = if method == "workspace/configuration" {
        let n = msg
            .pointer("/params/items")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        Value::Array(vec![Value::Null; n])
    } else {
        Value::Null
    };
    json!({ "jsonrpc": "2.0", "id": msg.get("id").cloned().unwrap_or(Value::Null), "result": result })
}

fn client_capabilities() -> Value {
    json!({
        "textDocument": {
            "synchronization": { "didSave": false, "dynamicRegistration": false },
            "hover": { "contentFormat": ["markdown", "plaintext"] },
            "definition": { "linkSupport": true },
            "references": {},
            "rename": { "prepareSupport": false },
            "codeAction": {
                "codeActionLiteralSupport": {
                    "codeActionKind": { "valueSet": ["quickfix", "refactor", "source"] }
                }
            },
            "formatting": {},
            "documentSymbol": { "hierarchicalDocumentSymbolSupport": true },
            "signatureHelp": {
                "signatureInformation": { "documentationFormat": ["markdown", "plaintext"] }
            },
            "completion": {
                "completionItem": {
                    "snippetSupport": false,
                    "documentationFormat": ["markdown", "plaintext"]
                }
            },
            "publishDiagnostics": { "relatedInformation": true }
        },
        "workspace": { "workspaceFolders": true, "configuration": true }
    })
}

impl std::fmt::Debug for NativeLspClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeLspClient")
            .field("command", &self.command)
            .field("ready", &self.is_ready())
            .finish()
    }
}

impl NativeLspClient {
    pub fn new(command: &str, args: &[String], workspace_root: &Path) -> Result<Self> {
        let mut cmd = Command::new(command);
        if !args.is_empty() {
            cmd.args(args);
        }
        cmd.current_dir(workspace_root);
        cmd.stdin(Stdio::piped());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::null());

        let mut child = cmd
            .spawn()
            .map_err(|e| anyhow!("Failed to spawn LSP server '{}': {e}", command))?;

        let stdin = child.stdin.take().expect("Failed to open LSP stdin");
        let stdout = child.stdout.take().expect("Failed to open LSP stdout");

        let stdin_writer = Arc::new(Mutex::new(Some(Box::new(stdin) as Box<dyn Write + Send>)));
        let pending_requests: Arc<Mutex<HashMap<i64, std::sync::mpsc::Sender<Value>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let diagnostics = Arc::new(RwLock::new(HashMap::new()));

        let pending_clone = pending_requests.clone();
        let diags_clone = diagnostics.clone();
        let reader_writer = stdin_writer.clone();
        let refresh_requested = Arc::new(AtomicBool::new(false));
        let refresh_reader = refresh_requested.clone();
        let server_label = std::path::Path::new(command)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| command.to_string());
        let server_label_for_client = server_label.clone();

        // Spawn background reader thread to process JSON-RPC responses & diagnostics
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut content_len: Option<usize> = None;
                loop {
                    let mut header = String::new();
                    match reader.read_line(&mut header) {
                        Ok(0) | Err(_) => return, // EOF or pipe closed
                        _ => {}
                    }
                    let trimmed = header.trim();
                    if trimmed.is_empty() {
                        break;
                    }
                    if trimmed.starts_with("Content-Length:") {
                        if let Ok(n) = trimmed["Content-Length:".len()..].trim().parse::<usize>() {
                            content_len = Some(n);
                        }
                    }
                }

                let len = match content_len {
                    Some(l) => l,
                    None => continue,
                };

                let mut buf = vec![0u8; len];
                if reader.read_exact(&mut buf).is_err() {
                    return;
                }

                let msg: Value = match serde_json::from_slice(&buf) {
                    Ok(v) => v,
                    Err(_) => continue,
                };

                // A message with both `id` and `method` is a request FROM the server.
                // It must be answered and must never be matched against our own
                // pending ids, which share the same integer space.
                if msg.get("method").is_some() && msg.get("id").is_some() {
                    if msg.get("method").and_then(Value::as_str) == Some("workspace/diagnostic/refresh") {
                        refresh_reader.store(true, Ordering::SeqCst);
                    }
                    let _ = write_frame_to(&reader_writer, &reply_to_server_request(&msg));
                    continue;
                }

                // Dispatch responses to pending requests
                if let Some(id) = msg.get("id").and_then(|v| v.as_i64()) {
                    if let Ok(mut pending) = pending_clone.lock() {
                        if let Some(sender) = pending.remove(&id) {
                            let _ = sender.send(msg);
                            continue;
                        }
                    }
                }

                // Dispatch incoming server notifications
                if msg.get("method").and_then(|m| m.as_str())
                    == Some("textDocument/publishDiagnostics")
                {
                    if let Some(params) = msg.get("params") {
                        if let Some(uri) = params.get("uri").and_then(|u| u.as_str()) {
                            let path = uri_to_path(uri);
                            let markers = params
                                .get("diagnostics")
                                .and_then(|d| d.as_array())
                                .map(|items| parse_diagnostics(items, &server_label))
                                .unwrap_or_default();

                            if let Ok(mut store) = diags_clone.write() {
                                store.insert(path, markers);
                            }
                        }
                    }
                }
            }
        });

        let ready = Arc::new(AtomicBool::new(false));
        let queued: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let client = Self {
            command: command.to_string(),
            process: Some(child),
            stdin_writer: stdin_writer.clone(),
            // id 1 is reserved for `initialize`.
            request_counter: AtomicI64::new(2),
            pending_requests: pending_requests.clone(),
            diagnostics,
            ready: ready.clone(),
            queued: queued.clone(),
            docs: Mutex::new(HashMap::new()),
            refresh_requested,
            label: server_label_for_client,
        };

        // Handshake on a background thread so the UI thread never blocks on a
        // cold rust-analyzer. The `initialize` response is awaited before
        // `initialized` is sent, as the spec requires; queued document
        // notifications are flushed only after that.
        let root_buf = workspace_root.to_path_buf();
        thread::spawn(move || {
            let (tx, rx) = std::sync::mpsc::channel();
            if let Ok(mut p) = pending_requests.lock() {
                p.insert(1, tx);
            }
            let init = json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {
                    "processId": std::process::id(),
                    "rootUri": path_to_uri(&root_buf),
                    "capabilities": client_capabilities(),
                    "workspaceFolders": [{ "uri": path_to_uri(&root_buf), "name": "workspace" }],
                }
            });
            if write_frame_to(&stdin_writer, &init).is_err()
                || rx.recv_timeout(Duration::from_secs(120)).is_err()
            {
                return; // never ready; requests keep failing fast
            }
            let _ = write_frame_to(
                &stdin_writer,
                &json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
            );
            if let Ok(mut q) = queued.lock() {
                for msg in q.drain(..) {
                    let _ = write_frame_to(&stdin_writer, &msg);
                }
                ready.store(true, Ordering::SeqCst);
            }
        });

        Ok(client)
    }

    /// True once the server has answered `initialize`. Requests made before
    /// then fail immediately instead of blocking the caller.
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    /// Open `path` on the server, or resync it if already open.
    pub fn did_open(&self, path: &Path, language_id: &str, text: &str) -> Result<()> {
        let hash = text_hash(text);
        {
            let mut docs = self.docs.lock().map_err(|_| anyhow!("docs poisoned"))?;
            if docs.contains_key(path) {
                drop(docs);
                return self.did_change(path, text);
            }
            docs.insert(path.to_path_buf(), (1, hash));
        }
        self.send_notification(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": path_to_uri(path),
                    "languageId": language_id,
                    "version": 1,
                    "text": text,
                }
            }),
        )
    }

    /// Send the full new text. No-op if the text is unchanged since the last
    /// send; errors if the document was never opened.
    pub fn did_change(&self, path: &Path, text: &str) -> Result<()> {
        let hash = text_hash(text);
        let version = {
            let mut docs = self.docs.lock().map_err(|_| anyhow!("docs poisoned"))?;
            let entry = docs
                .get_mut(path)
                .ok_or_else(|| anyhow!("didChange for a document that was never opened"))?;
            if entry.1 == hash {
                return Ok(());
            }
            entry.0 += 1;
            entry.1 = hash;
            entry.0
        };
        self.send_notification(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": path_to_uri(path), "version": version },
                "contentChanges": [{ "text": text }]
            }),
        )
    }

    pub fn request_hover(&self, path: &Path, row: usize, col: usize) -> Option<HoverInfo> {
        let uri = path_to_uri(path);
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": row, "character": col }
        });

        let resp = self
            .send_request_timeout("textDocument/hover", params, Duration::from_millis(800))
            .ok()?;
        let result = resp.get("result")?;
        if result.is_null() {
            return None;
        }

        let contents = result.get("contents")?;
        let docs = if let Some(s) = contents.as_str() {
            s.to_string()
        } else if let Some(obj) = contents.as_object() {
            obj.get("value")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        } else if let Some(arr) = contents.as_array() {
            arr.iter()
                .filter_map(|v| {
                    v.as_str()
                        .or_else(|| v.get("value").and_then(|s| s.as_str()))
                })
                .collect::<Vec<_>>()
                .join("\n\n")
        } else {
            String::new()
        };

        if docs.is_empty() {
            return None;
        }

        Some(HoverInfo {
            title: "LSP Hover".to_string(),
            signature: String::new(),
            docs,
            start_col: col,
            end_col: col + 1,
        })
    }

    pub fn request_definition(
        &self,
        path: &Path,
        row: usize,
        col: usize,
    ) -> Option<DefinitionLocation> {
        let uri = path_to_uri(path);
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": row, "character": col }
        });

        let resp = self
            .send_request_timeout(
                "textDocument/definition",
                params,
                Duration::from_millis(1000),
            )
            .ok()?;
        let result = resp.get("result")?;

        let loc = if let Some(arr) = result.as_array() {
            arr.first()?
        } else if result.is_object() {
            result
        } else {
            return None;
        };

        let target_uri = loc.get("uri").or_else(|| loc.get("targetUri"))?.as_str()?;
        let range = loc
            .get("range")
            .or_else(|| loc.get("targetSelectionRange"))?;
        let start = range.get("start")?;
        let def_row = start.get("line")?.as_u64()? as usize;
        let def_col = start.get("character")?.as_u64()? as usize;

        Some(DefinitionLocation {
            file_path: uri_to_path(target_uri),
            row: def_row,
            col: def_col,
            preview: String::new(),
        })
    }

    /// Request all references to symbol at (row, col) across workspace
    pub fn request_references(
        &self,
        path: &Path,
        row: usize,
        col: usize,
        include_declaration: bool,
    ) -> Vec<DefinitionLocation> {
        let uri = path_to_uri(path);
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": row, "character": col },
            "context": { "includeDeclaration": include_declaration }
        });

        let resp = match self.send_request_timeout(
            "textDocument/references",
            params,
            Duration::from_millis(1500),
        ) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };

        let result = match resp.get("result") {
            Some(v) if v.is_array() => v.as_array().unwrap(),
            _ => return Vec::new(),
        };

        result
            .iter()
            .filter_map(|loc| {
                let target_uri = loc.get("uri")?.as_str()?;
                let range = loc.get("range")?;
                let start = range.get("start")?;
                let ref_row = start.get("line")?.as_u64()? as usize;
                let ref_col = start.get("character")?.as_u64()? as usize;

                Some(DefinitionLocation {
                    file_path: uri_to_path(target_uri),
                    row: ref_row,
                    col: ref_col,
                    preview: String::new(),
                })
            })
            .collect()
    }

    /// Request outline / document symbols for a file
    pub fn request_document_symbols(&self, path: &Path) -> Vec<DocumentSymbol> {
        let uri = path_to_uri(path);
        let params = json!({
            "textDocument": { "uri": uri }
        });

        let resp = match self.send_request_timeout(
            "textDocument/documentSymbol",
            params,
            Duration::from_millis(1200),
        ) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };

        let result = match resp.get("result") {
            Some(v) if v.is_array() => v,
            _ => return Vec::new(),
        };

        parse_document_symbols(result)
    }

    pub fn request_completions(&self, path: &Path, row: usize, col: usize) -> Vec<CompletionItem> {
        let uri = path_to_uri(path);
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": row, "character": col }
        });

        let resp = match self.send_request_timeout(
            "textDocument/completion",
            params,
            Duration::from_millis(600),
        ) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };

        let result = match resp.get("result") {
            Some(v) => v,
            None => return Vec::new(),
        };

        let items = if let Some(arr) = result.as_array() {
            arr.clone()
        } else if let Some(items_arr) = result.get("items").and_then(|i| i.as_array()) {
            items_arr.clone()
        } else {
            Vec::new()
        };

        items
            .into_iter()
            .map(|item| {
                let label = item
                    .get("label")
                    .and_then(|l| l.as_str())
                    .unwrap_or("")
                    .to_string();
                let detail = item
                    .get("detail")
                    .and_then(|d| d.as_str())
                    .unwrap_or("")
                    .to_string();
                let insert_text = item
                    .get("insertText")
                    .and_then(|t| t.as_str())
                    .unwrap_or(&label)
                    .to_string();

                // Prefer the LSP textEdit: its range tells us exactly what to
                // replace on accept and its newText may differ from insertText.
                let (replace_start, insert_text) = if let Some(te) = item.get("textEdit") {
                    let range = te.get("range");
                    let start = range
                        .and_then(|r| r.get("start"))
                        .map(|s| {
                            (
                                s.get("line").and_then(|l| l.as_u64()).unwrap_or(0) as usize,
                                s.get("character").and_then(|c| c.as_u64()).unwrap_or(0) as usize,
                            )
                        });
                    let new_text = te
                        .get("newText")
                        .and_then(|t| t.as_str())
                        .map(|t| t.to_string())
                        .unwrap_or_else(|| insert_text.clone());
                    (start, new_text)
                } else {
                    (None, insert_text)
                };

                let docs = item
                    .get("documentation")
                    .and_then(|d| d.as_str())
                    .unwrap_or(&detail)
                    .to_string();

                let kind = match item.get("kind").and_then(|k| k.as_i64()) {
                    Some(2) | Some(3) => CompletionKind::Function,
                    Some(7) | Some(22) => CompletionKind::Struct,
                    Some(14) => CompletionKind::Keyword,
                    Some(15) => CompletionKind::Snippet,
                    _ => CompletionKind::Variable,
                };

                CompletionItem {
                    label,
                    kind,
                    detail,
                    insert_text,
                    replace_start,
                    docs,
                    source: "LSP".to_string(),
                }
            })
            .collect()
    }

    /// Request document formatting from LSP server
    pub fn request_formatting(
        &self,
        path: &Path,
        tab_size: usize,
        insert_spaces: bool,
    ) -> Result<Vec<LspTextEdit>> {
        let uri = path_to_uri(path);
        let params = json!({
            "textDocument": { "uri": uri },
            "options": {
                "tabSize": tab_size,
                "insertSpaces": insert_spaces
            }
        });

        let resp = self.send_request_timeout(
            "textDocument/formatting",
            params,
            Duration::from_millis(2000),
        )?;
        let result = resp.get("result").unwrap_or(&Value::Null);
        if result.is_null() {
            return Ok(Vec::new());
        }

        Ok(parse_text_edits(result))
    }

    /// Request code actions for a given range and current diagnostics
    pub fn request_code_actions(
        &self,
        path: &Path,
        start_row: usize,
        start_col: usize,
        end_row: usize,
        end_col: usize,
    ) -> Vec<LspCodeAction> {
        let uri = path_to_uri(path);
        let current_diags = self.get_diagnostics(path);
        let diags_json: Vec<Value> = current_diags
            .iter()
            .map(|d| {
                json!({
                    "range": {
                        "start": { "line": d.row, "character": d.start_col },
                        "end": { "line": d.row, "character": d.end_col }
                    },
                    "message": d.message,
                    "severity": match d.severity {
                        DiagnosticSeverity::Error => 1,
                        DiagnosticSeverity::Warning => 2,
                        DiagnosticSeverity::Information => 3,
                        DiagnosticSeverity::Hint => 4,
                    }
                })
            })
            .collect();

        let params = json!({
            "textDocument": { "uri": uri },
            "range": {
                "start": { "line": start_row, "character": start_col },
                "end": { "line": end_row, "character": end_col }
            },
            "context": {
                "diagnostics": diags_json
            }
        });

        let resp = match self.send_request_timeout(
            "textDocument/codeAction",
            params,
            Duration::from_millis(1200),
        ) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };

        let result = match resp.get("result") {
            Some(v) if v.is_array() => v.as_array().unwrap(),
            _ => return Vec::new(),
        };

        result
            .iter()
            .filter_map(|item| {
                let title = item.get("title")?.as_str()?.to_string();
                let kind = item
                    .get("kind")
                    .and_then(|k| k.as_str())
                    .map(|s| s.to_string());
                let is_preferred = item
                    .get("isPreferred")
                    .and_then(|p| p.as_bool())
                    .unwrap_or(false);
                let edit = item.get("edit").map(parse_workspace_edit);

                Some(LspCodeAction {
                    title,
                    kind,
                    is_preferred,
                    edit,
                })
            })
            .collect()
    }

    /// Request rename of symbol at (row, col) to new_name across workspace
    pub fn request_rename(
        &self,
        path: &Path,
        row: usize,
        col: usize,
        new_name: &str,
    ) -> Option<WorkspaceEdit> {
        let uri = path_to_uri(path);
        let params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": row, "character": col },
            "newName": new_name
        });

        let resp = self
            .send_request_timeout("textDocument/rename", params, Duration::from_millis(2000))
            .ok()?;
        let result = resp.get("result")?;
        if result.is_null() {
            return None;
        }

        Some(parse_workspace_edit(result))
    }

    /// Pull diagnostics for `path` (`textDocument/diagnostic`). Current
    /// rust-analyzer publishes once on open and then only answers pulls, so
    /// without this edits never refresh the markers. Blocks until the server has
    /// analysed the document: call from a worker thread. Servers without pull
    /// support answer with an error, which is a no-op here (they push instead).
    pub fn pull_diagnostics(&self, path: &Path) -> Result<()> {
        let res = self.send_request_timeout(
            "textDocument/diagnostic",
            json!({ "textDocument": { "uri": path_to_uri(path) } }),
            Duration::from_secs(30),
        )?;
        let Some(result) = res.get("result") else {
            return Ok(()); // error response: pull unsupported
        };
        if result.get("kind").and_then(Value::as_str) != Some("full") {
            return Ok(()); // "unchanged": keep what we have
        }
        let items = result.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        let markers = parse_diagnostics(&items, &self.label);
        if let Ok(mut store) = self.diagnostics.write() {
            store.insert(path.to_path_buf(), markers);
        }
        Ok(())
    }

    /// True once after the server asked for a diagnostics refresh.
    pub fn take_refresh_request(&self) -> bool {
        self.refresh_requested.swap(false, Ordering::SeqCst)
    }

    pub fn get_diagnostics(&self, path: &Path) -> Vec<DiagnosticMarker> {
        if let Ok(store) = self.diagnostics.read() {
            store.get(path).cloned().unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    pub fn get_all_diagnostics(&self) -> HashMap<PathBuf, Vec<DiagnosticMarker>> {
        if let Ok(store) = self.diagnostics.read() {
            store.clone()
        } else {
            HashMap::new()
        }
    }

    fn send_request(&self, method: &str, params: Value) -> Result<Value> {
        self.send_request_timeout(method, params, Duration::from_secs(5))
    }

    fn send_request_timeout(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value> {
        if !self.is_ready() {
            return Err(anyhow!("LSP server is still starting"));
        }
        let id = self.request_counter.fetch_add(1, Ordering::SeqCst);
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });

        let (tx, rx) = std::sync::mpsc::channel();
        if let Ok(mut pending) = self.pending_requests.lock() {
            pending.insert(id, tx);
        }

        self.write_frame(&msg)?;

        rx.recv_timeout(timeout)
            .map_err(|_| anyhow!("LSP request '{}' (id {}) timed out", method, id))
    }

    fn send_notification(&self, method: &str, params: Value) -> Result<()> {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        // Hold the queue lock across the ready check so a notification can't slip
        // between the flush and the flag flip and be sent out of order.
        if let Ok(mut q) = self.queued.lock() {
            if !self.is_ready() {
                q.push(msg);
                return Ok(());
            }
        }
        self.write_frame(&msg)
    }

    fn write_frame(&self, msg: &Value) -> Result<()> {
        write_frame_to(&self.stdin_writer, msg)
    }
}

impl Drop for NativeLspClient {
    fn drop(&mut self) {
        if let Some(mut child) = self.process.take() {
            let _ = child.kill();
        }
    }
}

pub fn path_to_uri(path: &Path) -> String {
    let normalized = path.to_string_lossy().replace('\\', "/");
    let mut enc = String::with_capacity(normalized.len());
    for b in normalized.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'_' | b'.' | b'~' => {
                enc.push(b as char)
            }
            _ => enc.push_str(&format!("%{b:02X}")),
        }
    }
    if enc.starts_with('/') {
        format!("file://{enc}")
    } else {
        format!("file:///{enc}")
    }
}

pub fn uri_to_path(uri: &str) -> PathBuf {
    let rest = uri.strip_prefix("file://").unwrap_or(uri);
    let raw = rest.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            let hex = std::str::from_utf8(&raw[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                bytes.push(v);
                i += 3;
                continue;
            }
        }
        bytes.push(raw[i]);
        i += 1;
    }
    let decoded = String::from_utf8_lossy(&bytes).into_owned();
    // `file:///C:/x` carries a drive letter behind the leading slash.
    let b = decoded.as_bytes();
    if b.len() > 2 && b[0] == b'/' && b[2] == b':' {
        PathBuf::from(decoded[1..].replace('/', "\\"))
    } else {
        PathBuf::from(decoded)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LspPosition {
    pub line: usize,
    pub character: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LspRange {
    pub start: LspPosition,
    pub end: LspPosition,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LspTextEdit {
    pub range: LspRange,
    pub new_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LspCodeAction {
    pub title: String,
    pub kind: Option<String>,
    pub is_preferred: bool,
    pub edit: Option<WorkspaceEdit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct WorkspaceEdit {
    pub changes: HashMap<PathBuf, Vec<LspTextEdit>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SymbolKind {
    File = 1,
    Module = 2,
    Namespace = 3,
    Package = 4,
    Class = 5,
    Method = 6,
    Property = 7,
    Field = 8,
    Constructor = 9,
    Enum = 10,
    Interface = 11,
    Function = 12,
    Variable = 13,
    Constant = 14,
    String = 15,
    Number = 16,
    Boolean = 17,
    Array = 18,
    Object = 19,
    Key = 20,
    Null = 21,
    EnumMember = 22,
    Struct = 23,
    Event = 24,
    Operator = 25,
    TypeParameter = 26,
}

impl SymbolKind {
    pub fn from_u64(val: u64) -> Self {
        match val {
            1 => SymbolKind::File,
            2 => SymbolKind::Module,
            3 => SymbolKind::Namespace,
            4 => SymbolKind::Package,
            5 => SymbolKind::Class,
            6 => SymbolKind::Method,
            7 => SymbolKind::Property,
            8 => SymbolKind::Field,
            9 => SymbolKind::Constructor,
            10 => SymbolKind::Enum,
            11 => SymbolKind::Interface,
            12 => SymbolKind::Function,
            13 => SymbolKind::Variable,
            14 => SymbolKind::Constant,
            15 => SymbolKind::String,
            16 => SymbolKind::Number,
            17 => SymbolKind::Boolean,
            18 => SymbolKind::Array,
            19 => SymbolKind::Object,
            20 => SymbolKind::Key,
            21 => SymbolKind::Null,
            22 => SymbolKind::EnumMember,
            23 => SymbolKind::Struct,
            24 => SymbolKind::Event,
            25 => SymbolKind::Operator,
            26 => SymbolKind::TypeParameter,
            _ => SymbolKind::Function,
        }
    }

    pub fn badge(&self) -> &'static str {
        match self {
            SymbolKind::Function | SymbolKind::Method | SymbolKind::Constructor => "fn",
            SymbolKind::Struct | SymbolKind::Class => "struct",
            SymbolKind::Enum => "enum",
            SymbolKind::Interface => "trait",
            SymbolKind::Module | SymbolKind::Namespace | SymbolKind::Package => "mod",
            SymbolKind::Constant => "const",
            SymbolKind::Variable | SymbolKind::Property | SymbolKind::Field => "var",
            _ => "sym",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DocumentSymbol {
    pub name: String,
    pub detail: Option<String>,
    pub kind: SymbolKind,
    pub range: LspRange,
    pub selection_range: LspRange,
    pub children: Vec<DocumentSymbol>,
}

pub fn parse_document_symbols(val: &Value) -> Vec<DocumentSymbol> {
    let arr = match val.as_array() {
        Some(a) => a,
        None => return Vec::new(),
    };

    arr.iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_string();
            let kind_num = item.get("kind")?.as_u64()?;
            let kind = SymbolKind::from_u64(kind_num);
            let detail = item
                .get("detail")
                .and_then(|d| d.as_str())
                .map(|s| s.to_string());

            let range_val = item
                .get("range")
                .or_else(|| item.get("location").and_then(|l| l.get("range")))?;
            let start = range_val.get("start")?;
            let end = range_val.get("end")?;
            let range = LspRange {
                start: LspPosition {
                    line: start.get("line")?.as_u64()? as usize,
                    character: start.get("character")?.as_u64()? as usize,
                },
                end: LspPosition {
                    line: end.get("line")?.as_u64()? as usize,
                    character: end.get("character")?.as_u64()? as usize,
                },
            };

            let sel_range = if let Some(sr) = item.get("selectionRange") {
                if let (Some(s), Some(e)) = (sr.get("start"), sr.get("end")) {
                    LspRange {
                        start: LspPosition {
                            line: s.get("line")?.as_u64()? as usize,
                            character: s.get("character")?.as_u64()? as usize,
                        },
                        end: LspPosition {
                            line: e.get("line")?.as_u64()? as usize,
                            character: e.get("character")?.as_u64()? as usize,
                        },
                    }
                } else {
                    range.clone()
                }
            } else {
                range.clone()
            };

            let children = item
                .get("children")
                .map(parse_document_symbols)
                .unwrap_or_default();

            Some(DocumentSymbol {
                name,
                detail,
                kind,
                range,
                selection_range: sel_range,
                children,
            })
        })
        .collect()
}

pub fn parse_text_edits(val: &Value) -> Vec<LspTextEdit> {
    let arr = match val.as_array() {
        Some(a) => a,
        None => return Vec::new(),
    };

    arr.iter()
        .filter_map(|item| {
            let range = item.get("range")?;
            let start = range.get("start")?;
            let end = range.get("end")?;
            let start_line = start.get("line")?.as_u64()? as usize;
            let start_char = start.get("character")?.as_u64()? as usize;
            let end_line = end.get("line")?.as_u64()? as usize;
            let end_char = end.get("character")?.as_u64()? as usize;
            let new_text = item.get("newText")?.as_str()?.to_string();

            Some(LspTextEdit {
                range: LspRange {
                    start: LspPosition {
                        line: start_line,
                        character: start_char,
                    },
                    end: LspPosition {
                        line: end_line,
                        character: end_char,
                    },
                },
                new_text,
            })
        })
        .collect()
}

pub fn parse_workspace_edit(val: &Value) -> WorkspaceEdit {
    let mut changes = HashMap::new();

    if let Some(changes_obj) = val.get("changes").and_then(|c| c.as_object()) {
        for (uri_str, edits_val) in changes_obj {
            let path = uri_to_path(uri_str);
            let edits = parse_text_edits(edits_val);
            changes.insert(path, edits);
        }
    }

    if let Some(doc_changes) = val.get("documentChanges").and_then(|dc| dc.as_array()) {
        for item in doc_changes {
            if let (Some(td), Some(edits_val)) = (item.get("textDocument"), item.get("edits")) {
                if let Some(uri_str) = td.get("uri").and_then(|u| u.as_str()) {
                    let path = uri_to_path(uri_str);
                    let edits = parse_text_edits(edits_val);
                    changes.entry(path).or_insert_with(Vec::new).extend(edits);
                }
            }
        }
    }

    WorkspaceEdit { changes }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_roundtrips_spaces_and_unicode() {
        let p = Path::new("/tmp/my proj/é/lib.rs");
        let uri = path_to_uri(p);
        assert_eq!(uri, "file:///tmp/my%20proj/%C3%A9/lib.rs");
        #[cfg(unix)]
        assert_eq!(uri_to_path(&uri), p);
    }

    #[test]
    fn windows_drive_uri_decodes_to_backslashes() {
        assert_eq!(
            uri_to_path("file:///C:/Users/a%20b/x.rs"),
            PathBuf::from("C:\\Users\\a b\\x.rs")
        );
    }

    #[cfg(unix)]
    #[test]
    fn unix_uri_keeps_its_leading_slash() {
        // Regression: the old decoder stripped the root slash, so diagnostics
        // published for `/home/x/a.rs` were stored under `home\x\a.rs`.
        assert_eq!(uri_to_path("file:///home/x/a.rs"), PathBuf::from("/home/x/a.rs"));
    }

    #[test]
    fn malformed_percent_escape_does_not_panic() {
        assert_eq!(uri_to_path("file:///a%zz%é"), PathBuf::from("/a%zz%é"));
        assert_eq!(uri_to_path("file:///a%4"), PathBuf::from("/a%4"));
    }

    #[test]
    fn server_requests_are_answered_with_their_own_id() {
        let cfg = json!({ "id": 7, "method": "workspace/configuration",
                          "params": { "items": [{}, {}, {}] } });
        let r = reply_to_server_request(&cfg);
        assert_eq!(r["id"], 7);
        assert_eq!(r["result"], json!([null, null, null]));

        let reg = json!({ "id": "abc", "method": "client/registerCapability", "params": {} });
        let r = reply_to_server_request(&reg);
        assert_eq!(r["id"], "abc");
        assert!(r["result"].is_null());
    }

    #[test]
    fn capabilities_advertise_every_request_the_client_makes() {
        let c = client_capabilities();
        for k in [
            "hover",
            "definition",
            "references",
            "rename",
            "codeAction",
            "formatting",
            "signatureHelp",
            "completion",
            "publishDiagnostics",
        ] {
            assert!(c["textDocument"].get(k).is_some(), "missing {k}");
        }
    }

    #[test]
    fn push_and_pull_share_one_marker_parser() {
        let items = vec![
            json!({"severity": 1, "message": "boom", "source": "rustc",
                   "range": {"start": {"line": 3, "character": 4}, "end": {"line": 3, "character": 9}}}),
            json!({"message": "zero width",
                   "range": {"start": {"line": 0, "character": 2}, "end": {"line": 0, "character": 2}}}),
            json!({"severity": 2, "message": "no range"}),
        ];
        let m = parse_diagnostics(&items, "srv");
        assert_eq!((m[0].row, m[0].start_col, m[0].end_col), (3, 4, 9));
        assert_eq!(m[0].severity, DiagnosticSeverity::Error);
        assert_eq!(m[0].source, "rustc");
        // Zero-width ranges are widened so something is drawn; missing source falls back.
        assert_eq!((m[1].start_col, m[1].end_col), (2, 3));
        assert_eq!(m[1].severity, DiagnosticSeverity::Hint);
        assert_eq!(m[1].source, "srv");
        assert_eq!((m[2].row, m[2].start_col, m[2].end_col), (0, 0, 1));
    }

    fn rust_analyzer_on_path() -> bool {
        Command::new("rust-analyzer")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    /// Real end-to-end: spawn rust-analyzer headless on a scratch crate, edit the
    /// buffer through `did_change`, and check hover, go-to-definition and
    /// diagnostics against the live server. Skipped when it isn't installed.
    #[test]
    fn rust_analyzer_hover_definition_and_diagnostics() {
        if !rust_analyzer_on_path() {
            // Not installed: nothing to test against.
            return;
        }
        // Canonical: on macOS temp_dir() is under the /var -> /private/var symlink and
        // rust-analyzer publishes diagnostics under the resolved path.
        let raw = std::env::temp_dir().join(format!("lsp-ra-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raw);
        std::fs::create_dir_all(raw.join("src")).unwrap();
        let dir = raw.canonicalize().unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"ra_probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        let src = "/// Adds two numbers.\npub fn add(a: i32, b: i32) -> i32 { a + b }\npub fn caller() -> i32 { add(1, 2) }\n";
        let file = dir.join("src").join("lib.rs");
        std::fs::write(&file, src).unwrap();

        let client = NativeLspClient::new("rust-analyzer", &[], &dir).unwrap();
        // Sent before the handshake finishes: must be queued, not lost.
        client.did_open(&file, "rust", src).unwrap();

        let deadline = std::time::Instant::now() + Duration::from_secs(90);
        while !client.is_ready() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(100));
        }
        assert!(client.is_ready(), "initialize handshake never completed");

        // `add` inside `caller`, line 2 (0-based).
        let col = src.lines().nth(2).unwrap().find("add(").unwrap() + 1;
        let mut hover = None;
        let mut def = None;
        while std::time::Instant::now() < deadline && (hover.is_none() || def.is_none()) {
            if hover.is_none() {
                hover = client.request_hover(&file, 2, col);
            }
            if def.is_none() {
                def = client.request_definition(&file, 2, col);
            }
            thread::sleep(Duration::from_millis(500));
        }
        let hover = hover.expect("no hover result from rust-analyzer");
        assert!(
            format!("{} {} {}", hover.title, hover.signature, hover.docs).contains("add"),
            "hover did not mention `add`: {hover:?}"
        );
        let def = def.expect("no definition result from rust-analyzer");
        assert_eq!(def.row, 1, "definition should land on `pub fn add` (0-based line 1)");
        assert_eq!(def.file_path.file_name(), file.file_name());

        // An edit that introduces a type mismatch (`i32` fn returning a str) must produce a diagnostic.
        let broken = src.replace("a + b", "\"x\"");
        client.did_change(&file, &broken).unwrap();
        // Pull, as the editor's worker does after each didChange.
        client.pull_diagnostics(&file).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        let mut diags = Vec::new();
        while std::time::Instant::now() < deadline && diags.is_empty() {
            diags = client.get_diagnostics(&file);
            if diags.is_empty() {
                let _ = client.pull_diagnostics(&file);
            }
        }
        assert!(
            diags
                .iter()
                .any(|d| d.severity == DiagnosticSeverity::Error && d.row == 1),
            "expected an error on line 1 after didChange, got {diags:?}"
        );

        drop(client);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
