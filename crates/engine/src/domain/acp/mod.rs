//! ACP (Agent Client Protocol) support, in both directions.
//!
//! * Client: [`client::AcpBackend`] spawns an external agent (Claude Code, Gemini
//!   CLI, Codex, or a user-defined command from [`registry`]) and drives it over
//!   stdio. File access ([`fs`]) and terminals ([`terminal`]) are served to the
//!   agent scoped to the workspace root; permission prompts surface as
//!   [`AcpEvent::Permission`].
//! * Server: [`server::serve`] exposes any [`AgentBackend`] to other ACP editors.
//!   The `vscodium-rust-acp` binary wires it to the built-in engine.
//!
//! Both sides talk through the [`AgentBackend`] trait and the UI-facing
//! [`AcpEvent`] stream, so the schema crate never leaks into the UI.

pub mod backend;
pub mod chunks;
pub mod client;
pub mod convert;
pub mod convert_out;
pub mod echo;
pub mod events;
pub mod external;
pub mod fs;
pub mod handlers;
pub mod harnesses;
pub mod profiles;
pub mod registry;
pub mod server;
pub mod target_guard;
pub mod terminal;
pub mod tool_bridge;

pub mod builtin;

#[cfg(test)]
mod tests;

pub use backend::{AgentBackend, EventSink};
pub use client::AcpBackend;
pub use events::{AcpEvent, PermissionOption, PermissionPrompt, PlanItem, StopKind, ToolInfo};
pub use profiles::{ClaudeProfile, ProfileAuth, ProfileStore};
pub use registry::{AcpError, AgentSpec};

#[cfg(test)]
mod tests_security;
