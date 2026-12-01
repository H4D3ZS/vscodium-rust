//! Shared building blocks: bounded buffers, capped file reads, workspace
//! confinement, tool lookup and hidden child processes.
//! Dependency-free so every other crate can use it.

pub mod capped_io;
pub mod confine;
pub mod env_flag;
pub mod process_ext;
pub mod redact;
pub mod ring;
pub mod runtime_env;
pub mod text;
pub mod tool_paths;

pub use capped_io::{read_bytes_capped, read_searchable_text, read_text_capped};
pub use confine::resolve_within;
pub use ring::CappedLines;
pub use text::{clip, drain_front_to_cap};
