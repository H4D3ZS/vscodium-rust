//! UI-facing ACP event model. Plain data (no schema-crate types) so panels and
//! the server backend can consume it without depending on the protocol crate.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StopKind {
    EndTurn,
    MaxTokens,
    Refused,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolInfo {
    pub id: String,
    pub title: String,
    /// "pending" | "in_progress" | "completed" | "failed"
    pub status: String,
    /// Text output attached to the call, if any.
    pub output: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    pub content: String,
    /// "pending" | "in_progress" | "completed"
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionOption {
    pub id: String,
    pub name: String,
    /// True for allow_once / allow_always.
    pub allow: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionPrompt {
    /// Resolve with `AcpBackend::resolve_permission(id, ..)`.
    pub id: u64,
    pub title: String,
    pub options: Vec<PermissionOption>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AcpEvent {
    Text(String),
    Thought(String),
    /// A new tool call, or an update merged by `id`.
    Tool(ToolInfo),
    Plan(Vec<PlanItem>),
    Diff { path: PathBuf, old: Option<String>, new: String },
    Permission(PermissionPrompt),
    Notice(String),
    Done(StopKind),
    Error(String),
}
