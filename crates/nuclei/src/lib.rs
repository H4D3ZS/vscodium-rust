//! A native, pure-Rust nuclei template engine.
//!
//! Models nuclei HTTP templates ([`template`]), evaluates their matchers and
//! extractors against a response ([`matcher`], [`extract`]) — pure and
//! offline — loads templates from YAML ([`loader`]), and runs them against a
//! live target over HTTP ([`exec`]). Only the HTTP protocol and the
//! `word`/`regex`/`status`/`size` matcher types are supported so far;
//! unsupported types (e.g. `dsl`, `binary`) deserialize but evaluate to a
//! non-match, so a full community template set loads and runs without panicking.
//!
//! Authorization is the caller's responsibility: [`exec::scan`] sends real
//! requests and must only be run against a scope-authorized target.

pub mod exec;
pub mod extract;
pub mod loader;
pub mod matcher;
mod regex_cache;
pub mod template;

pub use exec::{scan, scan_all, Finding};
pub use extract::run_extractors;
pub use loader::{load_dir, parse_template, Loaded};
pub use matcher::{matches, run_matchers, Response};
pub use template::{Condition, Extractor, HttpRequest, Info, Matcher, Template};

/// Generic client identifier — never leaks operator identity.
pub(crate) const USER_AGENT: &str = "vscodium-rust-nuclei";
/// Max bytes read from any one response body (caps memory per request).
pub(crate) const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
