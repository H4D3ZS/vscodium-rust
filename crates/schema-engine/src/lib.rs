//! Native JSON Schema engine: validation with source spans, completion, hover,
//! `$ref` resolution (local, bundled and cached remote) and schema association.
//!
//! Behaviour follows Microsoft's `vscode-json-languageservice` (MIT); the code
//! here is original. See `docs/third-party.md`.

pub mod assoc;
pub mod ast;
pub mod complete;
pub mod engine;
pub mod dialect;
pub mod fetch;
pub mod format_json;
pub mod glob;
pub mod hover;
pub mod json_parser;
mod json_scalar;
pub mod line_index;
pub mod loader;
#[cfg(feature = "lsp")]
pub mod lsp;
pub mod outline;
pub mod registry;
pub mod validate;

pub use ast::{Kind, Node, Prop, Seg};
pub use dialect::Dialect;
pub use registry::Registry;
