//! Extensions domain: Open VSX marketplace/VSIX (data only), keybindings,
//! context keys and agent skills. Executable extensions are native `.rs-vsix` processes and live in
//! `crates/ext-host`; no extension JS is run.

pub mod context_key;
pub mod keybindings;
pub mod hermes_skills;
pub mod skill_packs;
pub mod skills_lock;
