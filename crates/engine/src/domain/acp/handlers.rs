//! Client-side request handlers: what the IDE answers when an agent calls
//! `fs/*`, `terminal/*`, `session/request_permission` or sends `session/update`.

use super::backend::EventSink;
use super::convert;
use super::events::AcpEvent;
use super::fs;
use super::target_guard;
use super::terminal::{ExitInfo, Terminals};
use agent_client_protocol::v1::schema as acp;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tokio::sync::oneshot;

pub type PermissionReply = oneshot::Sender<Option<String>>;

/// State shared between the connection's handlers and the `AcpBackend` handle.
pub struct Shared {
    pub root: PathBuf,
    /// Sink of the turn currently in flight, if any.
    pub sink: Mutex<Option<EventSink>>,
    pub terminals: Terminals,
    permissions: Mutex<HashMap<u64, PermissionReply>>,
    next_permission: AtomicU64,
}

impl Shared {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            sink: Mutex::new(None),
            terminals: Terminals::default(),
            permissions: Mutex::new(HashMap::new()),
            next_permission: AtomicU64::new(1),
        }
    }

    pub fn emit(&self, event: AcpEvent) {
        if let Some(sink) = self.sink.lock().ok().and_then(|s| s.clone()) {
            let _ = sink.send(event);
        }
    }

    pub fn forward_update(&self, update: &acp::SessionUpdate) {
        for ev in convert::update_events(update) {
            self.emit(ev);
        }
    }

    pub fn read_file(&self, req: &acp::ReadTextFileRequest) -> Result<acp::ReadTextFileResponse, String> {
        fs::read_text(&self.root, &req.path, req.line, req.limit).map(acp::ReadTextFileResponse::new)
    }

    pub fn write_file(&self, req: &acp::WriteTextFileRequest) -> Result<acp::WriteTextFileResponse, String> {
        fs::write_text(&self.root, &req.path, &req.content)?;
        self.emit(AcpEvent::Notice(format!("Agent wrote {}", req.path.display())));
        Ok(acp::WriteTextFileResponse::new())
    }

    pub fn create_terminal(&self, req: &acp::CreateTerminalRequest) -> Result<acp::CreateTerminalResponse, String> {
        target_guard::check(&self.root, &req.command, &req.args)?;
        let env: Vec<(String, String)> = req.env.iter().map(|e| (e.name.clone(), e.value.clone())).collect();
        let id = self.terminals.create(
            &self.root,
            &req.command,
            &req.args,
            &env,
            req.cwd.as_deref(),
            req.output_byte_limit,
        )?;
        Ok(acp::CreateTerminalResponse::new(id))
    }

    pub fn terminal_output(&self, req: &acp::TerminalOutputRequest) -> Result<acp::TerminalOutputResponse, String> {
        let (out, truncated, exit) = self.terminals.output(&req.terminal_id.to_string())?;
        let resp = acp::TerminalOutputResponse::new(out, truncated);
        Ok(match exit {
            Some(e) => resp.exit_status(exit_status(e)),
            None => resp,
        })
    }

    pub async fn wait_terminal(&self, req: &acp::WaitForTerminalExitRequest) -> Result<acp::WaitForTerminalExitResponse, String> {
        let exit = self.terminals.wait_for_exit(&req.terminal_id.to_string()).await?;
        Ok(acp::WaitForTerminalExitResponse::new(exit_status(exit)))
    }

    /// Registers a permission prompt and shows it in the UI. With no turn in
    /// flight there is nobody to ask, so the receiver resolves to "cancelled".
    pub fn begin_permission(&self, req: &acp::RequestPermissionRequest) -> oneshot::Receiver<Option<String>> {
        let (tx, rx) = oneshot::channel();
        let id = self.next_permission.fetch_add(1, Ordering::Relaxed);
        let has_sink = self.sink.lock().map(|s| s.is_some()).unwrap_or(false);
        if has_sink {
            if let Ok(mut map) = self.permissions.lock() {
                map.insert(id, tx);
            }
            self.emit(AcpEvent::Permission(convert::permission_prompt(id, req)));
        } else {
            let _ = tx.send(None);
        }
        rx
    }

    /// `Some(option_id)` selects an option; `None` denies/cancels.
    pub fn resolve_permission(&self, id: u64, option: Option<String>) {
        if let Some(tx) = self.permissions.lock().ok().and_then(|mut m| m.remove(&id)) {
            let _ = tx.send(option);
        }
    }

    pub fn cancel_permissions(&self) {
        let pending: Vec<_> = self.permissions.lock().map(|mut m| m.drain().collect()).unwrap_or_default();
        for (_, tx) in pending {
            let _ = tx.send(None);
        }
    }
}

fn exit_status(e: ExitInfo) -> acp::TerminalExitStatus {
    acp::TerminalExitStatus::new().exit_code(e.code).signal(e.signal)
}
