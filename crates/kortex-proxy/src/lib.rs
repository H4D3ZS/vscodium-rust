//! Local inference proxies.
//!
//! - [`retrieval`]: injects workspace context from a `kortex_aim` catalog
//!   into prompts (Ollama / OpenAI / Anthropic shapes).
//! - [`kvcache`]: llama.cpp slot-save/restore prefix cache on disk, an
//!   optional exact-match response cache, and Anthropic-shape translation.

pub mod kvcache;
pub mod retrieval;
