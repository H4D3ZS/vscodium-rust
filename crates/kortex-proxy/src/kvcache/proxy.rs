//! HTTP proxy that fronts llama-server with disk-persistent prefix-cache reuse.
//!
//! Listens on `proxy_host:proxy_port`, forwards everything to `upstream_url`.
//! Two endpoints get special treatment:
//!
//!   POST /v1/chat/completions   — render messages, tokenize, prefix-match,
//!                                 restore slot, forward, save on completion.
//!   POST /v1/completions        — same flow with raw `prompt`.
//!
//! Anything else is a transparent reverse-proxy. SSE streams from upstream
//! are passed through byte-for-byte; we save the slot after stream end.

use anyhow::Result;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::{any, post};
use axum::Router;
use bytes::Bytes;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use super::llamacpp::LlamaCppClient;
use super::{forward::*, intercept::*, tier2::*};
use super::store::{plan_save_count, sha256_tokens_hex, slotbin_path, CacheStore};
use super::types::{KvCacheEntry, KvCacheOptions, KvCacheStats, SaveReason};

/// Snapshot of the most recent successful request, used by the shutdown flush
/// to persist whatever the live session ended up at. Mirrors ds4's "we always
/// know which prefix is live so we can save it on KV_REASON_SHUTDOWN" pattern.
#[derive(Debug, Clone, Default)]
pub struct LiveSession {
    pub tokens: Vec<u32>,
    pub prefix_text: String,
}

/// Shared proxy state. One per running proxy.
pub struct ProxyState {
    pub opts: KvCacheOptions,
    pub client: LlamaCppClient,
    pub store: Mutex<CacheStore>,
    pub http: reqwest::Client,
    pub shutdown_tx: tokio::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    /// Most recent (tokens, prefix_text) that flowed through a successful
    /// chat/completion. `flush_shutdown_checkpoint` reads this to persist a
    /// final snapshot on clean shutdown.
    pub live_session: Mutex<Option<LiveSession>>,
    /// Concrete caching tier resolved at startup (never `Auto`). Requests
    /// branch on this: `Kv` runs the KDKVC prefix path; anything else is a
    /// transparent passthrough until the response cache (Tier 2) ships.
    pub resolved_tier: super::types::CacheTier,
    /// Optional request rewriter (e.g. tool-schema compression) supplied by the
    /// host. `None` forwards bodies verbatim.
    pub rewriter: Option<Arc<dyn super::rewrite::RequestRewriter>>,
    /// Tier 2 exact-match response cache. Off unless `KORTEX_TIER2=1`; when off
    /// every request flows straight through to the tier logic below.
    pub tier2: Arc<super::response_cache::ResponseCache>,
    /// Message-boundary KV anchors (plan §2.6). Off unless `KORTEX_KV_ANCHORS=1`.
    pub anchors: super::anchors::AnchorConfig,
}

impl ProxyState {
    pub fn new(
        opts: KvCacheOptions,
        store: CacheStore,
        resolved_tier: super::types::CacheTier,
        rewriter: Option<Arc<dyn super::rewrite::RequestRewriter>>,
    ) -> Self {
        let client = LlamaCppClient::new(&opts.upstream_url, opts.slot_id);
        let http = reqwest::Client::builder()
            .pool_max_idle_per_host(8)
            // Long timeout: LLM responses can take minutes for big prompts.
            .timeout(std::time::Duration::from_secs(600))
            .build()
            .expect("reqwest client build");
        Self {
            opts,
            client,
            store: Mutex::new(store),
            http,
            shutdown_tx: tokio::sync::Mutex::new(None),
            live_session: Mutex::new(None),
            resolved_tier,
            rewriter,
            tier2: Arc::new(super::response_cache::ResponseCache::from_env()),
            anchors: super::anchors::AnchorConfig::from_env(),
        }
    }

    /// Opaque per-model identity folded into the Tier 2 cache key so a model
    /// swap can never serve a cross-model hit.
    pub(super) fn tier2_model_key(&self) -> String {
        let m = &self.opts.model;
        if m.model_id.is_empty() {
            self.opts.upstream_url.clone()
        } else {
            format!("{}|{}", m.model_id, m.tokenizer_hash)
        }
    }

    pub async fn current_stats(&self) -> KvCacheStats {
        let s = self.store.lock().await;
        s.stats()
    }

    /// Remember the token stream the most recent request operated on. The
    /// shutdown flush uses this to persist a final snapshot before exit.
    pub async fn note_live_session(&self, tokens: Vec<u32>, prefix_text: String) {
        let mut g = self.live_session.lock().await;
        *g = Some(LiveSession {
            tokens,
            prefix_text,
        });
    }
}

pub type SharedProxy = Arc<ProxyState>;

/// Spawn the proxy on its configured host:port. Returns a handle that, when
/// awaited, signals shutdown via oneshot.
pub async fn serve(state: SharedProxy) -> Result<tokio::task::JoinHandle<()>> {
    let addr: SocketAddr = format!("{}:{}", state.opts.proxy_host, state.opts.proxy_port).parse()?;
    let listener = TcpListener::bind(&addr).await?;

    let app = Router::new()
        .route("/v1/chat/completions", post(handle_chat_completions))
        .route("/v1/completions", post(handle_completions))
        .route("/v1/messages", post(handle_messages))
        .fallback(any(handle_passthrough))
        .with_state(state.clone());

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    *state.shutdown_tx.lock().await = Some(tx);

    let handle = tokio::spawn(async move {
        let server = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = rx.await;
            });
        if let Err(e) = server.await {
            tracing::error!("[kortex-kvcache] proxy server error: {}", e);
        }
    });
    tracing::info!(
        "[kortex-kvcache] proxy listening on http://{} → {}",
        addr,
        state.opts.upstream_url
    );
    Ok(handle)
}

pub async fn shutdown(state: &SharedProxy) {
    if let Some(tx) = state.shutdown_tx.lock().await.take() {
        let _ = tx.send(());
    }
}

/// Persist the live session as `SaveReason::Shutdown` if one exists. Called
/// from `stop` before the proxy is torn down, so a clean
/// restart can resume the latest in-flight conversation rather than starting
/// cold. Idempotent: if the live prefix is already cached we skip the save.
pub async fn flush_shutdown_checkpoint(state: &SharedProxy) -> Result<()> {
    let snapshot = {
        let g = state.live_session.lock().await;
        g.clone()
    };
    let Some(LiveSession { tokens, prefix_text }) = snapshot else {
        return Ok(());
    };
    let n = tokens.len() as u32;
    // Shutdown flush persists even long sessions → don't enforce cold_max.
    // Same gate/align helper as the normal save path so a shutdown entry is
    // interchangeable with the cold/continued ones (matchable at the same SHA).
    let Some(save_count) = plan_save_count(&state.opts, n, false) else {
        return Ok(());
    };
    let save_tokens = &tokens[..save_count as usize];
    let sha = sha256_tokens_hex(save_tokens);

    if state.store.lock().await.contains(&sha) {
        return Ok(());
    }
    let filename = format!("{}.slotbin", sha);
    if let Err(e) = state.client.save_slot(&filename).await {
        return Err(anyhow::anyhow!("shutdown save_slot failed: {}", e));
    }
    let slotbin = slotbin_path(&state.opts, &sha);
    let slotbin_size = std::fs::metadata(&slotbin).map(|m| m.len()).unwrap_or(0);
    let entry = KvCacheEntry {
        sha: sha.clone(),
        prefix_token_count: save_count,
        ctx_size: 0,
        created_at: KvCacheEntry::now_unix(),
        last_used_at: KvCacheEntry::now_unix(),
        hit_count: 0,
        slotbin_path: slotbin.to_string_lossy().into_owned(),
        slotbin_size,
        rendered_text: prefix_text.chars().take(2048).collect(),
        model: state.opts.model.clone(),
        save_reason: SaveReason::Shutdown,
    };
    let mut s = state.store.lock().await;
    s.put_with_reason(entry, SaveReason::Shutdown)
        .map_err(|e| anyhow::anyhow!("shutdown put failed: {}", e))?;
    tracing::info!(
        "[kortex-kvcache] SHUTDOWN flushed sha={} ({} tokens)",
        &sha[..8],
        save_count
    );
    Ok(())
}

// ─────────────────────── handlers ───────────────────────────────────────────

async fn handle_chat_completions(
    State(state): State<SharedProxy>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    tier2_around(state, headers, body, IntercepKind::Chat).await
}

async fn handle_completions(
    State(state): State<SharedProxy>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    tier2_around(state, headers, body, IntercepKind::Completion).await
}

// ───────────────────── helpers ─────────────────────────────────────────────

#[cfg(test)]
mod tests;
