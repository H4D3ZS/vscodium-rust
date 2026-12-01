//! The bounded event queue and log behind the native `EventSink`.
//!
//! Moved out of `src-native/src/engine_events.rs`, which keeps the
//! process-wide singleton and the `notify` helpers. See the parent module for
//! why anything testable lives here.
//!
//! The engine can burst (token deltas, index progress, video frames), so both
//! structures are capped: a shell that is slow to drain must not grow without
//! bound.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

use crate::EventSink;

/// Hard cap. The engine can burst (token deltas, index progress) and a shell
/// that is slow to drain must not grow without bound; oldest events are the
/// ones worth losing.
const MAX_QUEUED: usize = 512;

/// Kept for the Engine Log panel. Separate from the delivery queue, which is
/// drained by the tick — a log that consumed events would starve the handlers.
const MAX_HISTORY: usize = 300;

#[derive(Default)]
pub struct NativeSink {
    queue: Mutex<VecDeque<(String, Value)>>,
    history: Mutex<VecDeque<LoggedEvent>>,
}

/// One engine event, as the log shows it.
#[derive(Clone, Debug)]
pub struct LoggedEvent {
    pub name: String,
    /// Compact one-line rendering of the payload.
    pub summary: String,
    /// Seconds since the shell started, so the log reads as a timeline without
    /// needing a wall clock.
    pub at: f32,
}

fn started() -> std::time::Instant {
    static T: OnceLock<std::time::Instant> = OnceLock::new();
    *T.get_or_init(std::time::Instant::now)
}

/// Payload rendered to one short line: a token delta or a 2MB frame must not
/// turn the log into a memory leak.
fn summarize(payload: &Value) -> String {
    let text = match payload {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let one_line: String = text.chars().map(|c| if c == '\n' { ' ' } else { c }).collect();
    if one_line.chars().count() > 160 {
        format!("{}…", one_line.chars().take(160).collect::<String>())
    } else {
        one_line
    }
}

impl NativeSink {
    /// Take everything queued since the last call.
    pub fn drain(&self) -> Vec<(String, Value)> {
        self.queue
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }

    /// Most recent events, oldest first.
    pub fn history(&self) -> Vec<LoggedEvent> {
        self.history
            .lock()
            .map(|h| h.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear_history(&self) {
        if let Ok(mut h) = self.history.lock() {
            h.clear();
        }
    }
}

impl EventSink for NativeSink {
    fn emit(&self, event: &str, payload: Value) {
        if let Ok(mut h) = self.history.lock() {
            if h.len() >= MAX_HISTORY {
                h.pop_front();
            }
            h.push_back(LoggedEvent {
                name: event.to_string(),
                summary: summarize(&payload),
                at: started().elapsed().as_secs_f32(),
            });
        }
        if let Ok(mut q) = self.queue.lock() {
            if q.len() >= MAX_QUEUED {
                q.pop_front();
            }
            q.push_back((event.to_string(), payload));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn history_keeps_a_bounded_readable_record() {
        let s = NativeSink::default();
        s.emit("ai-content-delta", json!("hello\nworld"));
        s.emit("file-changed", json!({ "path": "a.rs" }));
        let h: Vec<LoggedEvent> = s.history.lock().unwrap().iter().cloned().collect();
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].name, "ai-content-delta");
        // Newlines are flattened so one event is one line.
        assert_eq!(h[0].summary, "hello world");
        assert!(h[1].summary.contains("a.rs"));

        // A huge payload is truncated rather than retained in full.
        s.emit("vphone-frame", json!("x".repeat(100_000)));
        let last = s.history.lock().unwrap().back().unwrap().clone();
        assert!(last.summary.chars().count() <= 161, "{}", last.summary.len());
        assert!(last.summary.ends_with('…'));

        // The log is bounded even under a flood.
        for i in 0..(MAX_HISTORY + 50) {
            s.emit("tick", json!(i));
        }
        assert_eq!(s.history.lock().unwrap().len(), MAX_HISTORY);
    }

    #[test]
    fn drains_in_order_and_caps_the_backlog() {
        let s = NativeSink::default();
        s.emit("a", json!(1));
        s.emit("b", json!(2));
        let got: Vec<String> = s
            .queue
            .lock()
            .unwrap()
            .iter()
            .map(|(e, _)| e.clone())
            .collect();
        assert_eq!(got, vec!["a", "b"]);

        // A burst past the cap drops the oldest, never the newest.
        for i in 0..(MAX_QUEUED + 10) {
            s.emit("flood", json!(i));
        }
        let q = s.queue.lock().unwrap();
        assert_eq!(q.len(), MAX_QUEUED);
        assert_eq!(q.back().unwrap().1, json!(MAX_QUEUED + 9));
    }
}
