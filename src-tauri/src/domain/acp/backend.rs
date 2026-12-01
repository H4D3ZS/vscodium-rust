//! The seam between conversations and whatever answers them.
//!
//! `AcpBackend` (client side) forwards to an external ACP agent; the built-in
//! engine implements it too so the same ACP server code can host either.

use super::events::{AcpEvent, StopKind};
use async_trait::async_trait;

/// Where a backend streams its events during one prompt turn.
pub type EventSink = tokio::sync::mpsc::UnboundedSender<AcpEvent>;

#[async_trait]
pub trait AgentBackend: Send + Sync {
    /// Human-readable backend name ("Built-in (local)", "Claude Code", ...).
    fn name(&self) -> String;

    /// Runs one user turn, streaming `Text`/`Tool`/... events into `sink`.
    /// Returns when the turn is over; the caller emits `Done`.
    async fn prompt(&self, text: String, sink: EventSink) -> Result<StopKind, String>;

    /// Asks the backend to stop the in-flight turn. Best effort.
    async fn cancel(&self);

    /// Tells the backend which directory the conversation is about.
    async fn set_workspace(&self, _root: std::path::PathBuf) {}

    /// Answers an `AcpEvent::Permission` the backend emitted earlier:
    /// `Some(option_id)` chooses an option, `None` denies.
    fn resolve_permission(&self, _id: u64, _option: Option<String>) {}
}

/// Runs a turn and appends the terminal `Done`/`Error` event to `sink`.
pub async fn run_turn(backend: &dyn AgentBackend, text: String, sink: EventSink) {
    let end = match backend.prompt(text, sink.clone()).await {
        Ok(kind) => AcpEvent::Done(kind),
        Err(e) => AcpEvent::Error(e),
    };
    let _ = sink.send(end);
}
