//! A native, pure-Rust nuclei template engine (work in progress).
//!
//! Phase 1 models nuclei HTTP templates and evaluates their matchers and
//! extractors against a response — pure, offline, and unit-tested. HTTP
//! execution, the YAML loader, the agent tool, and the template corpus land in
//! later phases (see progress.md). Only the HTTP protocol and the
//! `word`/`regex`/`status`/`size` matcher types are supported so far;
//! unsupported types (e.g. `dsl`, `binary`) deserialize but evaluate to a
//! non-match, so loading a full template set never panics.

pub mod extract;
pub mod matcher;
pub mod template;

pub use extract::run_extractors;
pub use matcher::{matches, run_matchers, Response};
pub use template::{Condition, Extractor, HttpRequest, Info, Matcher, Template};
