//! Pure Rust Monaco-style editor engine: buffer, cursors, folding, wrapping,
//! diffing, tokenizing, LSP plumbing and the VSX language services.
//!
//! This subtree was born in `src-native/src/editor/engine` and moved here so
//! its ~100 tests can run at all — see the parent module for why nothing
//! testable stays in the shell crate. It has no gpui dependency; the two files
//! that did (`vsx/manifest.rs`, `vsx/manager.rs`) stayed behind.
//!
//! `src-native` re-exports this module as `crate::editor::engine`, so every
//! call site there reads exactly as it did before.

pub mod bracket_pairs;
pub mod buffer;
pub mod code_actions;
pub mod completion;
pub mod completion_provider;
pub mod cursor;
pub mod decorations;
pub mod diff;
pub mod edit_proposal;
pub mod find_replace;
pub mod folding;
pub mod ghost_text;
pub mod history;
pub mod inlay_hints;
pub mod lsp;
pub mod minimap;
pub mod model;
pub mod multi_cursor;
pub mod references;
pub mod rename;
pub mod snippets;
pub mod sticky_scroll;
pub mod tokenizer;
pub mod vsx;
pub mod wrap;

pub use bracket_pairs::*;
pub use buffer::*;
pub use code_actions::*;
pub use completion::*;
pub use cursor::*;
pub use decorations::*;
pub use diff::*;
pub use find_replace::*;
pub use folding::*;
pub use ghost_text::*;
pub use history::*;
pub use inlay_hints::*;
pub use lsp::*;
pub use minimap::*;
pub use model::*;
pub use multi_cursor::*;
pub use references::*;
pub use rename::*;
pub use snippets::*;
pub use sticky_scroll::*;
pub use tokenizer::*;
pub use vsx::*;
pub use wrap::*;
