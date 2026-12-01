//! Language-server plumbing shared by `vscodium-json-ls` and `vscodium-yaml-ls`.
//! A front end implements [`Language`]; [`run_stdio`] does the rest.

mod config;
mod convert;
mod diag;
mod handlers;
mod server;

pub use config::Config;
pub use server::{run, run_stdio};

use crate::ast::Node;
use crate::complete::Syntax;
use crate::json_parser::SyntaxError;
use serde_json::Value;

/// Documents larger than this get no language features (bounded memory and latency).
pub const MAX_DOC_BYTES: usize = 16 * 1024 * 1024;
/// Diagnostics beyond this count are dropped.
pub const MAX_DIAGNOSTICS: usize = 1000;

#[derive(Debug, Default)]
pub struct Parsed {
    /// One tree per document (several for multi-document YAML).
    pub roots: Vec<Node>,
    pub errors: Vec<SyntaxError>,
    pub warnings: Vec<SyntaxError>,
    pub comments: Vec<(usize, usize)>,
    /// Byte ranges whose whitespace is significant (YAML block scalars).
    pub protected: Vec<(usize, usize)>,
}

/// Text and tree used to answer a completion request. Front ends may patch a
/// half-typed line so it parses; only bytes at or after the cursor may change.
pub struct View {
    pub text: String,
    pub parsed: Parsed,
    /// Whether the key under the cursor already has its `:` in the real document
    /// (`None`: infer from `text`). Set when `text` was patched to parse.
    pub key_colon: Option<bool>,
}

pub trait Language: Send + Sync + 'static {
    fn name(&self) -> &'static str;
    fn syntax(&self) -> Syntax;
    fn trigger_characters(&self) -> Vec<String>;
    /// `path` is the file path, used for dialect choices such as `.jsonc`.
    fn parse(&self, text: &str, path: &str) -> Parsed;
    /// Schema declared inside the document itself (YAML modeline).
    fn declared_schema(&self, _text: &str, _path: &str) -> Option<String> {
        None
    }
    /// Run schema validation even when the document has syntax errors.
    fn validate_despite_errors(&self) -> bool {
        true
    }
    fn completion_view(&self, text: &str, _offset: usize, path: &str) -> View {
        View { text: text.to_string(), parsed: self.parse(text, path), key_colon: None }
    }
    /// Reformat the whole document; `None` when it cannot be formatted safely.
    fn format(&self, text: &str, parsed: &Parsed, tab_size: usize, insert_spaces: bool) -> Option<String>;
    /// Merge a client settings object (`{"json": {...}}` or `{"yaml": {...}}`) into `cfg`.
    fn apply_settings(&self, settings: &Value, cfg: &mut Config);
}
