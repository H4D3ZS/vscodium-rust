//! Tier 2: exact-match response cache wrapped around the intercepted path.

use axum::body::Body;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use futures::StreamExt;
use std::sync::Arc;

use super::proxy::*;
use super::intercept::*;

/// Tier 2 wrapper around [`handle_intercepted`]. A full-request exact match is
/// answered from the response cache without ever touching the upstream; a miss
/// runs the normal path and tees the response bytes into the cache once the
/// stream completes cleanly. A no-op unless `KORTEX_TIER2=1`.
pub(super) async fn tier2_around(
    state: SharedProxy,
    headers: HeaderMap,
    body: Bytes,
    kind: IntercepKind,
) -> Response {
    if !state.tier2.enabled() {
        return handle_intercepted(state, headers, body, kind).await;
    }
    let model_key = state.tier2_model_key();
    let key = match state.tier2.key_for(&body, &model_key) {
        Some(k) => k,
        None => return handle_intercepted(state, headers, body, kind).await,
    };

    if let Some(hit) = state.tier2.get(&key) {
        tracing::info!("[kortex-tier2] HIT {}", &key[..8]);
        return replay_cached(hit);
    }

    let resp = handle_intercepted(state.clone(), headers, body, kind).await;
    capture_for_tier2(state, key, resp).await
}

/// Serve a cached response byte-for-byte, tagged so a client can tell.
pub(super) fn replay_cached(hit: super::response_cache::CachedResponse) -> Response {
    let mut b = Response::builder()
        .status(StatusCode::OK)
        .header("content-type", hit.content_type.clone())
        .header("x-kortex-cache", "hit");
    if hit.is_sse {
        b = b.header("cache-control", "no-cache");
    }
    b.body(Body::from(hit.body.clone())).unwrap_or_else(|_| {
        (StatusCode::INTERNAL_SERVER_ERROR, "tier2 replay build failed").into_response()
    })
}

/// Ceiling on how much of one response we buffer to consider caching. Beyond
/// this we stop collecting and forward the rest untouched.
pub(super) const TIER2_CAPTURE_CAP: usize = super::response_cache::MAX_ENTRY_BYTES;

/// Pass `resp` through unchanged while teeing its body; on clean completion,
/// store it under `key` if [`ResponseCache::validate`] accepts it.
pub(super) async fn capture_for_tier2(state: SharedProxy, key: String, resp: Response) -> Response {
    let (parts, body) = resp.into_parts();

    // Only successful, non-replayed responses are worth capturing.
    if parts.status != StatusCode::OK || parts.headers.contains_key("x-kortex-cache") {
        return Response::from_parts(parts, body);
    }
    let content_type = parts
        .headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();
    let is_sse = content_type.contains("text/event-stream");
    let model_id = state.tier2_model_key();

    let collected = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let sink = collected.clone();
    let mut overflowed = false;

    let teed = body
        .into_data_stream()
        .map(move |chunk| {
            if let Ok(ref b) = chunk {
                if !overflowed {
                    let mut g = sink.lock().unwrap_or_else(|p| p.into_inner());
                    if g.len() + b.len() <= TIER2_CAPTURE_CAP {
                        g.extend_from_slice(b);
                    } else {
                        overflowed = true;
                        g.clear(); // don't hold a partial giant body
                    }
                }
            }
            chunk.map_err(std::io::Error::other)
        })
        .chain(futures::stream::once(async move {
            let buf = {
                let mut g = collected.lock().unwrap_or_else(|p| p.into_inner());
                std::mem::take(&mut *g)
            };
            if super::response_cache::ResponseCache::validate(200, is_sse, &buf) {
                state.tier2.store(
                    key,
                    super::response_cache::CachedResponse {
                        status: 200,
                        content_type,
                        body: Bytes::from(buf),
                        is_sse,
                        model_id,
                        created_at: super::response_cache::now_unix(),
                    },
                );
                tracing::info!("[kortex-tier2] STORE");
            }
            Ok::<Bytes, std::io::Error>(Bytes::new())
        }));

    let mut out = Response::builder().status(parts.status);
    for (k, v) in parts.headers.iter() {
        out = out.header(k, v);
    }
    out.body(Body::from_stream(teed))
        .unwrap_or_else(|_| (StatusCode::BAD_GATEWAY, "tier2 capture build failed").into_response())
}
