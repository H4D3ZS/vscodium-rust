//! Engine → native UI event bridge.
//!
//! The engine emits UI events through `EventSink` (`EditorState::emit`). The
//! WebView shell installed a `TauriSink`; the native shell installed nothing,
//! so every engine event was dropped on the floor — including
//! `tool_permission_request`, which is why a dangerous tool used to stall for
//! its full 60s timeout and then auto-deny whenever auto-approve was off.
//!
//! This sink is the native counterpart: emits land in a bounded queue that the
//! render tick drains (`HadesNativeState::poll_engine_events`). Sinks must be
//! cheap and non-blocking, so nothing here does I/O or waits on the UI.
//!
//! The queue and log themselves live in the engine crate
//! (`domain::shell::event_log`) so their caps are covered by tests; what stays
//! here is the process-wide instance and the helpers that post into it.

use std::sync::{Arc, OnceLock};

use serde_json::Value;
use vscode_rust_app::EventSink;

pub use vscode_rust_app::domain::shell::event_log::{LoggedEvent, NativeSink};

/// Process-wide sink, installed on the headless `EditorState`.
pub fn sink() -> Arc<NativeSink> {
    static SINK: OnceLock<Arc<NativeSink>> = OnceLock::new();
    SINK.get_or_init(|| Arc::new(NativeSink::default())).clone()
}

/// Take everything queued since the last call.
pub fn drain() -> Vec<(String, Value)> {
    sink().drain()
}

/// Post a user-facing message from a worker thread.
///
/// The toast manager lives on the UI thread, so background work routes through
/// the same queue the render tick already drains.
pub fn notify(message: impl Into<String>) {
    sink().emit("user-notification", serde_json::json!({ "message": message.into() }));
}

/// Report a newer release, for the status-bar chip.
pub fn sink_emit_update(latest: &str, url: &str) {
    sink().emit(
        "update-available",
        serde_json::json!({ "latest": latest, "url": url }),
    );
}

/// Most recent engine events, oldest first.
pub fn history() -> Vec<LoggedEvent> {
    sink().history()
}

pub fn clear_history() {
    sink().clear_history();
}
