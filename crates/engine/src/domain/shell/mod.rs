//! Shell logic — pure, testable pieces of the native UI.
//!
//! These modules were born in `src-native`, but `cargo test --lib` cannot build
//! that crate's test harness on this machine: rustc recurses to hundreds of
//! parser frames on the 78k-line test binary and dies with SIGBUS (a guard-page
//! hit, not disk pressure — it reproduces with 41 GiB free). Raising
//! `RUST_MIN_STACK` stops the crash but leaves the parse pathologically slow.
//!
//! So everything here that does not touch gpui lives in the engine crate
//! instead, where `cargo test --lib` runs the whole suite in seconds. The rule
//! that already governed this split still holds: no `tauri::` imports, so
//! `src-native` links this crate with `default-features = false`.
//!
//! `src-native` re-exports these modules at their original paths, so call sites
//! read exactly as they did before the move.

pub mod agent;
pub mod build_studio;
pub mod chat_store;
pub mod claude_import;
pub use editor as editor_engine;
pub mod event_log;
pub mod jobs;
pub mod proposals;
pub mod remote;
pub mod slash;
pub mod task_index;
pub mod trajectory;
pub mod usage_stats;
