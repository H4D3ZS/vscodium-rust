//! Hook for host-supplied request rewriting (for example tool-schema
//! compression) that runs before the prefix is hashed, so the KV cache keys on
//! what is actually sent upstream.

use serde_json::Value;

/// Rewrites an OpenAI-style chat request body in place.
pub trait RequestRewriter: Send + Sync {
    /// Returns `true` when `body` was modified and must be re-serialized.
    fn rewrite_chat(&self, body: &mut Value) -> bool;
}

/// Builds the rewriter once the upstream's capabilities are known.
/// The argument is whether the upstream honours grammar-constrained decoding.
pub type RewriterFactory<'a> = &'a dyn Fn(bool) -> Option<std::sync::Arc<dyn RequestRewriter>>;
