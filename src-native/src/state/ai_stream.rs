//! Streaming side of an agent turn: the chunk handler that feeds the shared
//! `AiTurnState` buffers and the background thread that runs the engine.
//!
//! Memory: `append_capped` bounds the answer / reasoning buffers, so a runaway
//! generation cannot grow them without limit. Keep every write to them going
//! through it.

use super::*;
use ::engine::domain::ai::engine::types::AiRequest;
use std::sync::atomic::{AtomicBool, Ordering};

/// Shared handles into the turn state that the chunk handler writes to.
struct TurnSinks {
    streamed_content: Arc<Mutex<String>>,
    streamed_thoughts: Arc<Mutex<String>>,
    tool_calls: Arc<Mutex<Vec<ChatToolCall>>>,
    live_tokens_count: Arc<Mutex<usize>>,
    live_tokens_per_sec: Arc<Mutex<f64>>,
    live_elapsed_secs: Arc<Mutex<f64>>,
    live_mtp_rate: Arc<Mutex<Option<f64>>>,
    final_metrics: Arc<Mutex<Option<TokenMetrics>>>,
}

impl TurnSinks {
    fn from_turn(turn: &Arc<Mutex<AiTurnState>>) -> Self {
        let t = turn.lock().unwrap_or_else(|e| e.into_inner());
        Self {
            streamed_content: t.streamed_content.clone(),
            streamed_thoughts: t.streamed_thoughts.clone(),
            tool_calls: t.tool_calls.clone(),
            live_tokens_count: t.live_tokens_count.clone(),
            live_tokens_per_sec: t.live_tokens_per_sec.clone(),
            live_elapsed_secs: t.live_elapsed_secs.clone(),
            live_mtp_rate: t.live_mtp_rate.clone(),
            final_metrics: t.final_metrics.clone(),
        }
    }
}

/// The JSON payload of a `[TAG:{...}]` control chunk, if `chunk` is one.
/// `Some(None)` means the tag was present but its payload did not parse; the
/// chunk is still consumed.
fn control_payload(chunk: &str, tag: &str) -> Option<Option<serde_json::Value>> {
    let start = chunk.find(tag)?;
    let Some(end) = chunk[start..].find(']') else {
        return Some(None);
    };
    Some(serde_json::from_str(&chunk[start + tag.len()..start + end]).ok())
}

fn num_u(v: &serde_json::Value, k: &str) -> Option<usize> {
    v.get(k).and_then(|x| x.as_u64()).map(|n| n as usize)
}

fn num_f(v: &serde_json::Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}

fn on_metrics(v: &serde_json::Value, s: &TurnSinks) {
    let (pred_tps, pred_n) = (num_f(v, "predicted_per_second"), num_u(v, "predicted_n"));
    let (draft_n, draft_accepted) = (num_u(v, "draft_n"), num_u(v, "draft_n_accepted"));
    let mtp_rate = match (draft_accepted, draft_n) {
        (Some(acc), Some(d)) if d > 0 => Some((acc as f64 / d as f64) * 100.0),
        _ => None,
    };
    if let (Some(tps), Ok(mut x)) = (pred_tps, s.live_tokens_per_sec.lock()) {
        *x = tps;
    }
    if let (Some(rate), Ok(mut x)) = (mtp_rate, s.live_mtp_rate.lock()) {
        *x = Some(rate);
    }
    if let (Some(n), Ok(mut x)) = (pred_n, s.live_tokens_count.lock()) {
        *x = n;
    }
    let metrics = TokenMetrics {
        predicted_per_second: pred_tps,
        predicted_tokens: pred_n,
        predicted_ms: num_f(v, "predicted_ms"),
        prompt_per_second: num_f(v, "prompt_per_second"),
        prompt_ms: num_f(v, "prompt_ms"),
        cache_n: num_u(v, "cache_n"),
        draft_tokens: draft_n,
        draft_accepted,
        mtp_acceptance_rate: mtp_rate,
    };
    if let Ok(mut fm) = s.final_metrics.lock() {
        *fm = Some(metrics);
    }
}

fn on_stream_stats(v: &serde_json::Value, s: &TurnSinks) {
    if let (Some(cnt), Ok(mut c)) = (
        v.get("tokens").and_then(|x| x.as_u64()),
        s.live_tokens_count.lock(),
    ) {
        *c = cnt as usize;
    }
    if let (Some(tps), Ok(mut x)) = (num_f(v, "tps"), s.live_tokens_per_sec.lock()) {
        *x = tps;
    }
    if let (Some(el), Ok(mut e)) = (num_f(v, "elapsed"), s.live_elapsed_secs.lock()) {
        *e = el;
    }
}

fn on_tool_start(v: &serde_json::Value, s: &TurnSinks) {
    let name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let args = v
        .get("args")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if name.is_empty() {
        return;
    }
    if let Ok(mut tc) = s.tool_calls.lock() {
        tc.push(ChatToolCall {
            name,
            args,
            output: None,
            completed: false,
            duration_ms: None,
        });
    }
}

fn on_tool_end(v: &serde_json::Value, s: &TurnSinks) {
    let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("");
    if let Ok(mut tc) = s.tool_calls.lock() {
        if let Some(tool) = tc.iter_mut().rev().find(|t| t.name == name && !t.completed) {
            tool.completed = true;
        }
    }
}

/// Handle `[METRICS:..]`, `[STREAM_STATS:..]`, `[TOOL_START:..]`, `[TOOL_END:..]`.
/// Returns true when the chunk was a control message and is fully consumed.
fn intercept_control(chunk: &str, s: &TurnSinks) -> bool {
    type Handler = fn(&serde_json::Value, &TurnSinks);
    let handlers: [(&str, Handler); 4] = [
        ("[METRICS:", on_metrics),
        ("[STREAM_STATS:", on_stream_stats),
        ("[TOOL_START:", on_tool_start),
        ("[TOOL_END:", on_tool_end),
    ];
    for (tag, handler) in handlers {
        if let Some(payload) = control_payload(chunk, tag) {
            if let Some(v) = payload {
                handler(&v, s);
            }
            return true;
        }
    }
    false
}

/// Route plain text into the answer or reasoning buffer, tracking `<think>` spans.
fn route_text(chunk: &str, s: &TurnSinks, in_thinking: &AtomicBool) {
    let mut remaining = chunk;
    while !remaining.is_empty() {
        if in_thinking.load(Ordering::SeqCst) {
            if let Some(end_pos) = remaining.find("</think>") {
                let thought_part = &remaining[..end_pos];
                if !thought_part.is_empty() {
                    append_capped(&s.streamed_thoughts, thought_part, THOUGHT_BUF_CAP);
                }
                in_thinking.store(false, Ordering::SeqCst);
                remaining = &remaining[end_pos + 8..];
            } else {
                append_capped(&s.streamed_thoughts, remaining, THOUGHT_BUF_CAP);
                break;
            }
        } else if let Some(start_pos) = remaining.find("<think>") {
            let content_part = &remaining[..start_pos];
            if !content_part.is_empty() {
                append_capped(&s.streamed_content, content_part, STREAM_BUF_CAP);
            }
            in_thinking.store(true, Ordering::SeqCst);
            remaining = &remaining[start_pos + 7..];
        } else {
            append_capped(&s.streamed_content, remaining, STREAM_BUF_CAP);
            break;
        }
    }
}

/// Reset the turn and build the chunk callback that streams into it.
pub(crate) fn start_turn_stream(turn: &Arc<Mutex<AiTurnState>>) -> Arc<dyn Fn(&str) + Send + Sync> {
    if let Ok(mut t) = turn.lock() {
        t.reset();
    }
    let sinks = TurnSinks::from_turn(turn);
    let in_thinking = AtomicBool::new(false);
    Arc::new(move |chunk: &str| {
        if chunk.is_empty() || intercept_control(chunk, &sinks) {
            return;
        }
        route_text(chunk, &sinks, &in_thinking);
    })
}

/// The assistant message that closes a turn: the answer on success, an
/// explanatory notice on failure.
fn finished_message(
    result: Result<String, impl std::fmt::Display>,
    t: &AiTurnState,
    now: String,
) -> ChatMessage {
    match result {
        Ok(content) => {
            let thoughts = t
                .streamed_thoughts
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default();
            let stream_txt = t
                .streamed_content
                .lock()
                .map(|s| s.clone())
                .unwrap_or_default();
            let text = if content.trim().is_empty() {
                stream_txt
            } else {
                content
            };
            let mut msg = ChatMessage::assistant(text);
            msg.thoughts = if thoughts.trim().is_empty() {
                None
            } else {
                Some(thoughts)
            };
            msg.tool_calls = t.tool_calls.lock().map(|tc| tc.clone()).unwrap_or_default();
            msg.token_metrics = t.final_metrics.lock().ok().and_then(|m| m.clone());
            msg.timestamp = now;
            msg
        }
        Err(e) => {
            let err_str = e.to_string();
            let advice = if err_str.contains("refused")
                || err_str.contains("connect")
                || err_str.contains("error sending request")
                || err_str.contains("timeout")
            {
                "\nTip: Local models are prioritized. Verify Lemonade daemon on 127.0.0.1:13305 or llama-server on :8001 and allow GPU VRAM loading."
            } else {
                ""
            };
            let mut msg = ChatMessage::assistant(format!("[Local AI notice]: {err_str}{advice}"));
            msg.timestamp = now;
            msg
        }
    }
}

/// Run the autonomous loop on a background thread and publish the final
/// message into `turn.finished_turn`.
pub(crate) fn spawn_turn(
    engine: Arc<::engine::ai_engine::Sentient>,
    req: AiRequest,
    on_chunk: Arc<dyn Fn(&str) + Send + Sync>,
    turn: Arc<Mutex<AiTurnState>>,
) {
    std::thread::Builder::new()
        .name("ai-autonomous-loop".to_string())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let now = chrono::Local::now().format("%H:%M:%S").to_string();
            let Ok(rt) = rt else { return };
            let result = rt.block_on(async { engine.autonomous_loop(req, Some(on_chunk)).await });
            if let Ok(mut t) = turn.lock() {
                t.is_running = false;
                let final_msg = finished_message(result, &t, now);
                if let Ok(mut fin) = t.finished_turn.lock() {
                    *fin = Some(final_msg);
                }
            }
        })
        .expect("Failed to spawn ai agent loop thread");
}
