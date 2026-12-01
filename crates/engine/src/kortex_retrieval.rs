//! In-process retrieval proxy. The router, catalog build and lifecycle live in
//! `kortex_proxy::retrieval`; this module resolves what only the engine knows:
//! the upstream (KV-cache proxy, then Akashic), the embedding model, and the
//! editor state.

use std::path::PathBuf;
use std::sync::Arc;

pub use kortex_proxy::retrieval::{status, RetrievalStatus};

use crate::EventSink;

/// Everything `start` needs, resolved by the caller.
pub struct StartOptions {
    /// Workspace root the `.aim` catalog is built from.
    pub root: PathBuf,
    /// Local OpenAI-compatible backend (Lemonade); also the embedder endpoint.
    pub backend: String,
    /// Rebuild the catalog even if one exists.
    pub rebuild: bool,
    /// Receives `aim-index-progress` events while a catalog is built.
    pub sink: Option<Arc<dyn EventSink>>,
}

/// Start the retrieval proxy on `127.0.0.1:1536`. Returns the bound port.
pub async fn start(opts: StartOptions) -> Result<u16, String> {
    let StartOptions {
        root,
        backend,
        rebuild,
        sink,
    } = opts;
    let backend = backend.trim_end_matches('/').to_string();
    // Compose the two kortex layers: if the KV-slot cache proxy is up, forward
    // *through* it so a request gets both the smaller retrieved prompt AND
    // prefix-reuse. The catalog is always built against the real backend's
    // embedder, not the proxy.
    let upstream = crate::kortex_kvcache::running_proxy_urls()
        .map(|(proxy_url, _)| proxy_url)
        .unwrap_or_else(|| backend.clone());
    // Offline knowledge layer: route through Akashic when it's installed.
    let upstream = crate::akashic::ensure_running(&upstream)
        .await
        .unwrap_or(upstream);
    let embed_model = crate::domain::indexing::embeddings::default_embed_model().to_string();
    let events = sink.map(|s| -> kortex_proxy::retrieval::EventFn {
        Arc::new(move |event, payload| s.emit(event, payload))
    });
    kortex_proxy::retrieval::start(kortex_proxy::retrieval::StartOptions {
        root,
        backend,
        upstream,
        embed_model,
        rebuild,
        events,
    })
    .await
}

/// Stop the retrieval proxy and the Akashic sidecar it may have started.
pub async fn stop() -> Result<(), String> {
    kortex_proxy::retrieval::stop().await?;
    crate::akashic::stop();
    Ok(())
}

/// Convenience for the IDE: resolve the root (explicit `root`, else the editor's
/// active root, else cwd) and the backend from `EditorState`, then `start`.
pub async fn start_for_state(
    state: &Arc<crate::EditorState>,
    root: Option<String>,
    rebuild: bool,
) -> Result<u16, String> {
    let root = match root.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        Some(r) => PathBuf::from(r),
        None => state
            .editor
            .active_root
            .lock()
            .await
            .clone()
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))),
    };
    let backend = state.ai.engine.lemonade_base().await;
    let sink = state.event_sink.read().ok().and_then(|g| g.clone());
    start(StartOptions {
        root,
        backend,
        rebuild,
        sink,
    })
    .await
}
