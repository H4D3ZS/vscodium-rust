//! Error type shared by the crate.

use std::fmt;

#[derive(Debug)]
pub enum DapError {
    Io(std::io::Error),
    Json(serde_json::Error),
    /// Malformed or unexpected wire data.
    Protocol(String),
    /// The adapter answered `success: false`.
    Adapter(String),
    Timeout(String),
    /// The connection closed before a response arrived.
    Closed,
    /// Adapter binary missing; the string is a user-facing install hint.
    NotInstalled(String),
    /// A workspace-declared config needs user approval before it runs.
    NotApproved(String),
}

pub type Result<T> = std::result::Result<T, DapError>;

impl fmt::Display for DapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "io: {e}"),
            Self::Json(e) => write!(f, "json: {e}"),
            Self::Protocol(m) => write!(f, "protocol: {m}"),
            Self::Adapter(m) => write!(f, "adapter: {m}"),
            Self::Timeout(m) => write!(f, "timed out: {m}"),
            Self::Closed => write!(f, "debug adapter connection closed"),
            Self::NotInstalled(m) | Self::NotApproved(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for DapError {}

impl From<std::io::Error> for DapError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<serde_json::Error> for DapError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}
