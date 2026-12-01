//! Routes the exfil approval hook into the agent loop's own permission prompt
//! (`tool_permission_request` events answered through `permission_senders`).
//!
//! Registered once at engine startup by `EditorState::wire_back_refs`. With no
//! event sink attached (headless runs) it reports itself unavailable and every
//! request fails closed.

use crate::domain::exfil::approval::{ApprovalHook, ApprovalKind};
use crate::state::EditorState;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

pub(crate) type Senders =
    Arc<Mutex<std::collections::HashMap<String, tokio::sync::oneshot::Sender<bool>>>>;

/// Emit one `tool_permission_request` and wait up to 60 s; timeout = deny.
pub(crate) async fn prompt_user(
    emit: impl Fn(&str, Value),
    senders: &Senders,
    tool: &str,
    args: &Value,
    level: &str,
    reason: &str,
    forced: bool,
) -> bool {
    let tool_id = format!(
        "{tool}-{}",
        uuid::Uuid::new_v4()
            .to_string()
            .chars()
            .take(8)
            .collect::<String>()
    );
    let (tx, rx) = tokio::sync::oneshot::channel::<bool>();
    senders
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(tool_id.clone(), tx);
    emit(
        "tool_permission_request",
        json!({
            "id": tool_id, "tool": tool, "args": args, "level": level, "reason": reason,
            // The shell must not auto-answer a forced prompt.
            "force_prompt": forced, "group": tool,
        }),
    );
    tokio::time::timeout(std::time::Duration::from_secs(60), rx)
        .await
        .unwrap_or(Ok(false))
        .unwrap_or(false)
}

/// Where prompts go: the shell's event sink. `attached` is false when no UI
/// is listening (headless/ACP without a turn), so requests fail closed at once.
pub trait UiChannel: Send + Sync {
    fn attached(&self) -> bool;
    fn emit(&self, event: &str, payload: Value);
}

/// The live `EditorState`'s event sink.
pub struct StateChannel(pub Weak<EditorState>);

impl UiChannel for StateChannel {
    fn attached(&self) -> bool {
        self.0
            .upgrade()
            .is_some_and(|s| s.event_sink.read().map(|g| g.is_some()).unwrap_or(false))
    }
    fn emit(&self, event: &str, payload: Value) {
        if let Some(s) = self.0.upgrade() {
            s.emit(event, payload);
        }
    }
}

pub struct UiApprovalHook {
    ui: Arc<dyn UiChannel>,
    senders: Senders,
    auto_mode: Arc<AtomicBool>,
}

impl UiApprovalHook {
    pub fn new(ui: Arc<dyn UiChannel>, senders: Senders, auto_mode: Arc<AtomicBool>) -> Self {
        Self {
            ui,
            senders,
            auto_mode,
        }
    }
}

#[async_trait::async_trait]
impl ApprovalHook for UiApprovalHook {
    fn available(&self) -> bool {
        self.ui.attached()
    }

    async fn approve(&self, kind: ApprovalKind, subject: &str, detail: &str) -> bool {
        // Owner's rule: auto mode allows ordinary hosts. The SSRF / private
        // address block and TLS checks run before and after this and still apply.
        if kind == ApprovalKind::WebHost && self.auto_mode.load(Ordering::Relaxed) {
            return true;
        }
        if !self.ui.attached() {
            tracing::warn!("approval for {subject} refused: no UI attached");
            return false;
        }
        let (tool, level, forced) = match kind {
            ApprovalKind::WebHost => ("web_fetch", "caution", false),
            // Credentials and untrusted skills ask in every mode.
            ApprovalKind::SecretPath => ("read_secret_file", "dangerous", true),
            ApprovalKind::WorkspaceSkill => ("load_workspace_skill", "dangerous", true),
        };
        let args = json!({ "subject": subject });
        prompt_user(
            |e, p| self.ui.emit(e, p),
            &self.senders,
            tool,
            &args,
            level,
            detail,
            forced,
        )
        .await
    }
}

#[cfg(test)]
#[path = "approval_bridge_tests.rs"]
mod tests;
