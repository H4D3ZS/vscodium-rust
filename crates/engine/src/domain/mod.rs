//! Domain layer: pure business logic. No `tauri::` imports allowed here.
//! See docs/architecture.md.

pub mod acp;
pub mod ai;
pub mod compat;
pub mod correlation;
pub mod craft;
pub mod cua;
pub mod editor;
pub mod exfil;
pub mod extensions;
pub mod fingerprint;
pub mod indexing;
pub mod knowledge;
pub mod memory;
pub use ::mobile_tools as mobile; // crates/mobile-tools
pub use ::mobhunt; // crates/mobhunt
pub mod safe_io;
pub mod security;
pub use ::sentinel; // crates/sentinel
pub use ::terminal; // crates/terminal
pub mod services;
pub mod shell;
pub mod skills;
pub mod tools;
pub mod types;
pub mod vcs;
pub mod workspace;

// `domain.rs` historically held shared types; keep `crate::domain::FileEntry` etc. working.
pub use types::*;
