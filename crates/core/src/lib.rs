//! Shared building blocks: bounded buffers and size-capped file reads.
//! Dependency-free so every other crate can use it.

pub mod capped_io;
pub mod confine;
pub mod env_flag;
pub mod redact;
pub mod ring;
pub mod runtime_env;
pub mod text;

pub use capped_io::{read_bytes_capped, read_searchable_text, read_text_capped};
pub use confine::resolve_within;
pub use ring::CappedLines;
pub use text::{clip, drain_front_to_cap};
