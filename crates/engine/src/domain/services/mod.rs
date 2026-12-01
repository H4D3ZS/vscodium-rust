//! Services domain: auth/account lifecycle.
//! (ai_auth webui-session + enterprise governance/audit modules exist on disk but
//! are intentionally left unwired — out of scope for the account restore.)

/// Build Studio bridge client (prompt → app, SSE progress). No tauri.
pub mod automation;
pub mod build_bridge;
/// The environment spawned processes get: login-shell PATH capture, one tool
/// resolver, proxy passthrough. No tauri — both shells spawn tools.
pub use core_kit::runtime_env;
/// Release feed check + notes (never installs). No tauri.
pub mod update_check;
/// Provider templates + per-model capabilities (no tauri: both shells use it).
pub mod provider_catalog;
pub mod readiness;
pub mod workflow;
