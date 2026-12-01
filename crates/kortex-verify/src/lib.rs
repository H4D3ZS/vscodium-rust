//! Compiler-in-the-loop verification of proposed code patches.
//!
//! * `shadow`: copy a workspace to a temp dir, apply a patch, run `cargo check`.
//! * `verify`: the retry loop that feeds compiler errors back to a patch source.
//! * `lemonade`: a patch source backed by a local OpenAI-compatible server.
//! * `diagnostic`: parsed compiler messages and a simple severity score.

pub mod diagnostic;
pub mod lemonade;
pub mod shadow;
pub mod verify;

pub use diagnostic::{score as diagnostics_score, Diagnostic, Span};
pub use shadow::{ReasoningLoop, ShadowVFS, SymbolicVerifier};
