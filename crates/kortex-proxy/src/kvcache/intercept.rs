//! The cached chat/completion path: prefix extraction, slot restore, forward.

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use serde_json::Value;
use std::sync::Arc;

use super::proxy::*;
use super::{forward::*, save::*, tier2::*};

#[derive(Debug, Clone, Copy)]
pub(super) enum IntercepKind {
    Chat,
    Completion,
}

impl IntercepKind {
    pub(super) fn path(self) -> &'static str {
        match self {
            IntercepKind::Chat => "/v1/chat/completions",
            IntercepKind::Completion => "/v1/completions",
        }
    }
}

/// `POST /v1/messages` — Anthropic Messages API (Claude Code). Plan §2.3.
///
/// Translate the request to OpenAI shape, run it through the same
/// KV-cache + harness + Tier 2 path as `/v1/chat/completions` (forcing a
/// non-streamed upstream call), then translate the response back. If the client
/// asked for a stream, the finished Anthropic message is rendered as a
/// well-formed SSE event sequence (emitted whole, not token-timed).
pub(super) async fn handle_messages(
    State(state): State<SharedProxy>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let a: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("invalid JSON: {e}")).into_response(),
    };
    let wants_stream = a.get("stream").and_then(Value::as_bool).unwrap_or(false);

    let mut openai_req = match super::anthropic::anthropic_to_openai(&a) {
        Ok(v) => v,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("translate: {e}")).into_response(),
    };
    // Always call upstream non-streamed; synthesize the Anthropic stream after.
    openai_req["stream"] = Value::Bool(false);
    let openai_body = match serde_json::to_vec(&openai_req) {
        Ok(v) => Bytes::from(v),
        Err(e) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, format!("serialize: {e}")).into_response()
        }
    };

    let resp = tier2_around(state, headers, openai_body, IntercepKind::Chat).await;
    let (parts, rbody) = resp.into_parts();
    if parts.status != StatusCode::OK {
        return Response::from_parts(parts, rbody); // surface upstream errors verbatim
    }
    let raw = match axum::body::to_bytes(rbody, 32 * 1024 * 1024).await {
        Ok(b) => b,
        Err(e) => {
            return (StatusCode::BAD_GATEWAY, format!("read upstream: {e}")).into_response()
        }
    };
    let openai_resp: Value = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(_) => return (StatusCode::BAD_GATEWAY, "upstream did not return JSON").into_response(),
    };
    let msg = super::anthropic::openai_response_to_anthropic(&openai_resp);

    let (content_type, payload) = if wants_stream {
        ("text/event-stream", super::anthropic::anthropic_message_to_sse(&msg))
    } else {
        ("application/json", msg.to_string())
    };
    let mut b = Response::builder()
        .status(StatusCode::OK)
        .header("content-type", content_type);
    if wants_stream {
        b = b.header("cache-control", "no-cache");
    }
    b.body(Body::from(payload))
        .unwrap_or_else(|_| (StatusCode::INTERNAL_SERVER_ERROR, "messages build failed").into_response())
}

/// Restore the longest cached prefix of `tokens` into the slot, recording the hit
/// or miss. Returns the prefix tokens actually restored (0 on a miss or a failed
/// restore), which feeds the compute trace.
async fn restore_prefix(state: &SharedProxy, tokens: &[u32]) -> u32 {
    let prefix_hit = {
        let store = state.store.lock().await;
        store.longest_prefix(tokens)
    };
    let Some(m) = prefix_hit else {
        tracing::info!("[kortex-kvcache] MISS ({} tokens)", tokens.len());
        state.store.lock().await.record_miss();
        return 0;
    };
    // If restore fails, fall through to a normal request: llama-server just
    // prefills from scratch.
    let filename = format!("{}.slotbin", m.sha);
    match state.client.restore_slot(&filename).await {
        Ok(r) => {
            let n_restored = r.n_restored.unwrap_or(m.prefix_token_count);
            tracing::info!("[kortex-kvcache] HIT sha={} ({} tokens restored)", &m.sha[..8], n_restored);
            let mut store = state.store.lock().await;
            let _ = store.touch(&m.sha);
            store.record_skipped_tokens(n_restored);
            n_restored
        }
        Err(e) => {
            tracing::warn!("[kortex-kvcache] slot restore failed for {}: {}", &m.sha[..8], e);
            state.store.lock().await.record_miss();
            0
        }
    }
}

pub(super) async fn handle_intercepted(
    state: SharedProxy,
    headers: HeaderMap,
    body: Bytes,
    kind: IntercepKind,
) -> Response {
    // Tier gate: KV-slot reuse only runs when the upstream was detected to
    // support llama.cpp slot save/restore. For `Response` (no slot API — Tier 2
    // not yet implemented) and `Off`, this is a transparent passthrough so the
    // proxy is always safe to sit in front of any OpenAI-compatible server.
    if state.resolved_tier != super::types::CacheTier::Kv {
        return forward_raw(&state, headers, body, kind.path()).await;
    }

    // Parse the body as JSON. If it doesn't parse, just transparently forward.
    let mut parsed: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return forward_raw(&state, headers, body, "/v1/chat/completions").await;
        }
    };

    // Deterministic request compression (opt-in). Rewrites the tool block into a
    // compact Hermes-style signature list so a big agent harness fits a small
    // n_ctx. Runs BEFORE prefix extraction so the KV cache keys on what is
    // actually sent upstream. `body` is replaced with the rewritten bytes.
    let body: Bytes = match (&state.rewriter, kind) {
        (Some(rw), IntercepKind::Chat) if rw.rewrite_chat(&mut parsed) => {
            match serde_json::to_vec(&parsed) {
                Ok(v) => Bytes::from(v),
                Err(_) => body, // serialization shouldn't fail; keep original if it does
            }
        }
        _ => body,
    };

    // Extract the prefix text. Best-effort — if we can't, we just forward and
    // skip caching for this request.
    let (prefix_text, is_stream) = match kind {
        IntercepKind::Chat => (
            extract_chat_prefix_text(&parsed),
            parsed.get("stream").and_then(|v| v.as_bool()).unwrap_or(false),
        ),
        IntercepKind::Completion => (
            parsed.get("prompt").and_then(|v| v.as_str()).map(String::from),
            parsed.get("stream").and_then(|v| v.as_bool()).unwrap_or(false),
        ),
    };

    let upstream_path = kind.path();

    let prefix_text = match prefix_text {
        Some(s) if !s.is_empty() => s,
        _ => return forward_raw(&state, headers, body, upstream_path).await,
    };

    // Tokenise the prefix so we can apply ds4-style boundary alignment.
    let tokens = match state.client.tokenize(&prefix_text).await {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!("[kortex-kvcache] tokenize failed: {}", e);
            return forward_raw(&state, headers, body, upstream_path).await;
        }
    };

    let prefix_hit_tokens = restore_prefix(&state, &tokens).await;

    // Best-effort compute-trace line (no-op unless KORTEX_COMPUTE_TRACE is set).
    if super::trace::compute_trace_path().is_some() {
        let kind_str = match kind {
            IntercepKind::Chat => "chat",
            IntercepKind::Completion => "completion",
        };
        super::trace::append(&super::trace::TraceRecord::new(
            uuid::Uuid::new_v4().to_string(),
            kind_str,
            tokens.len() as u32,
            prefix_hit_tokens,
        ));
    }

    let _ = is_stream; // streaming vs non-streaming both go through the same path

    // Forward the original body unmodified — llama-server's cache_prompt
    // logic detects the restored slot's prefix automatically and skips
    // re-prefilling the matching tokens.
    forward_raw_with_callback(
        &state,
        headers,
        body,
        upstream_path,
        Some(SaveAfterStream {
            tokens: Arc::new(tokens),
            prefix_text: Arc::new(prefix_text),
        }),
    )
    .await
}

/// Render the chat messages to a deterministic "prefix text" we can tokenize.
///
/// This is intentionally not the model's exact chat template — we'd have to
/// pull and run a Jinja-like template from the GGUF metadata for that. Instead
/// we render to a canonical, role-tagged form that llama-server's tokenizer
/// can chew through. Cache hits land on identical message arrays, which is
/// exactly the coding-agent / Claude-Code repeat-prompt case.
pub(super) fn extract_chat_prefix_text(body: &Value) -> Option<String> {
    let messages = body.get("messages")?.as_array()?;
    if messages.is_empty() {
        return None;
    }
    // Drop the trailing message — that's the new user turn we want to be the
    // "suffix" so the rest of the conversation is the cache key.
    let take = messages.len().saturating_sub(1);
    if take == 0 {
        return None;
    }
    let mut s = String::new();
    for m in messages.iter().take(take) {
        let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("user");
        let content = m.get("content").and_then(|v| v.as_str()).unwrap_or("");
        s.push('<');
        s.push_str(role);
        s.push('>');
        s.push_str(content);
        s.push('<');
        s.push_str("/");
        s.push_str(role);
        s.push('>');
        s.push('\n');
    }
    Some(s)
}
