//! The KV-slot cache proxy lives in the `kortex-proxy` crate; this module
//! re-exports it and supplies the engine-side request rewriter (harness
//! tool-schema compression) the proxy calls before hashing a prefix.

use std::sync::Arc;

pub use kortex_proxy::kvcache::*;

use serde_json::Value;

use crate::domain::ai::reliability_stats::compress_recorded;
use kortex_harness::HarnessConfig;

struct HarnessRewriter(HarnessConfig);

impl RequestRewriter for HarnessRewriter {
    fn rewrite_chat(&self, body: &mut Value) -> bool {
        let report = compress_recorded(body, &self.0);
        if report.applied {
            tracing::info!(
                "[kortex-harness] {} tools -> {} inline + {} compacted (~{} tok saved)",
                report.tools_in,
                report.tools_inline_out,
                report.tools_compacted,
                report.saved()
            );
        }
        report.applied
    }
}

/// Harness rewriter configured from the environment, or `None` when
/// `KORTEX_HARNESS` is off. A grammar is never requested from an upstream that
/// would not honour it (it would silently break generation on a plain
/// OpenAI-compatible server).
pub fn harness_rewriter(grammar_ok: bool) -> Option<Arc<dyn RequestRewriter>> {
    let mut cfg = HarnessConfig::from_env();
    cfg.constrain_grammar = cfg.constrain_grammar && grammar_ok;
    if !cfg.enabled {
        return None;
    }
    tracing::info!(
        "[kortex-kvcache] harness compression ON (grammar={})",
        cfg.constrain_grammar
    );
    Some(Arc::new(HarnessRewriter(cfg)))
}

/// Start the KV-cache proxy with the harness rewriter attached.
pub async fn kortex_kvcache_start(opts: KvCacheOptions) -> Result<u16, String> {
    start_with(opts, &harness_rewriter).await
}

/// Stop the KV-cache proxy.
pub async fn kortex_kvcache_stop() -> Result<(), String> {
    stop().await
}
