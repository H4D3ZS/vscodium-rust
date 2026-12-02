//! Open VSX (open-vsx.org) client + declarative extension data + language-server detection.
//!
//! Extensions are never executed: only their `contributes` data is read and, where the
//! extension bundles or names a native language server, that server is launched by the IDE
//! as a separate process (after the user confirmed it). The registry is Open VSX only.

pub mod api;
mod assets;
pub mod extract;
pub mod http;
pub mod install;
pub mod installed;
pub mod langconfig;
pub mod manifest;
pub mod platform;
pub mod registry;
pub mod server;
pub mod snippets;
pub mod store;
pub mod themes;

/// Fixed registry. Never the Microsoft Marketplace.
pub const OPEN_VSX: &str = "https://open-vsx.org";

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Http(String),
    Json(String),
    Io(String),
    NoPlatform(String),
    Integrity(String),
    TooLarge(u64),
    Unsafe(String),
    Invalid(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Http(m) => write!(f, "http: {m}"),
            Error::Json(m) => write!(f, "json: {m}"),
            Error::Io(m) => write!(f, "io: {m}"),
            Error::NoPlatform(m) => write!(f, "no build for platform: {m}"),
            Error::Integrity(m) => write!(f, "integrity check failed: {m}"),
            Error::TooLarge(n) => write!(f, "download exceeds size cap ({n} bytes)"),
            Error::Unsafe(m) => write!(f, "unsafe archive: {m}"),
            Error::Invalid(m) => write!(f, "invalid: {m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e.to_string())
    }
}
