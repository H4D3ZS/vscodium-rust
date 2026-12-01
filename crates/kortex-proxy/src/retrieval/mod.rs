//! Workspace retrieval proxy: injects `.aim` catalog chunks into the last user
//! turn of Ollama, OpenAI and Anthropic style requests.
//!
//! - [`server`]: axum router and upstream forwarding.
//! - [`inject`]: payload rewriting per request dialect.
//! - [`context`]: query extraction, gating and catalog search under a time budget.
//! - [`host`]: in-process lifecycle (`start` / `stop` / `status`) on `127.0.0.1:1536`.

pub mod context;
pub mod host;
pub mod inject;
pub mod server;

pub use host::{start, status, stop, EventFn, RetrievalStatus, StartOptions};
