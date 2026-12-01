//! Renderer-agnostic event sink.
//!
//! All engine-side UI events go through this trait so the engine is not tied
//! to any renderer. The native (gpui) shell provides its own sink (often a
//! no-op, since the engine also exposes pollable `Arc<Mutex<…>>` buffers —
//! `activity_log`, `chat_stream_buf`, `pending_proposals`).

use serde_json::Value;
use std::future::Future;

/// Spawn a detached background future that is safe to call even when no tokio
/// runtime is in context (e.g. during the synchronous `EditorState::new` /
/// `Sentient::new` construction path, before the gpui runtime is up).
///
/// Bare `tokio::spawn` panics with "there is no reactor running" without an
/// ambient runtime. Instead, spawn on the current runtime if one exists,
/// otherwise stand up a dedicated std::thread with its own current-thread
/// runtime.
pub fn spawn_detached<F>(fut: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => {
            handle.spawn(fut);
        }
        Err(_) => {
            std::thread::Builder::new()
                .name("detached-task".into())
                .spawn(move || {
                    if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        rt.block_on(fut);
                    }
                })
                .ok();
        }
    }
}

/// Fire-and-forget UI event emission. Implementations must be cheap and
/// non-blocking; a failed emit is swallowed (the engine never depends on it).
pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
}

/// Convenience for an optional sink held behind a lock: emit only if set.
impl<T: EventSink + ?Sized> EventSink for std::sync::Arc<T> {
    fn emit(&self, event: &str, payload: Value) {
        (**self).emit(event, payload)
    }
}

