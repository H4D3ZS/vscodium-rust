//! Capabilities an extension can declare. Each needs the user's approval.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capability {
    WorkspaceRead,
    WorkspaceWrite,
    SettingsRead,
    LanguageFeatures,
    Http,
}

impl Capability {
    pub const ALL: [Capability; 5] = [
        Capability::WorkspaceRead,
        Capability::WorkspaceWrite,
        Capability::SettingsRead,
        Capability::LanguageFeatures,
        Capability::Http,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Capability::WorkspaceRead => "workspace-read",
            Capability::WorkspaceWrite => "workspace-write",
            Capability::SettingsRead => "settings-read",
            Capability::LanguageFeatures => "language-features",
            Capability::Http => "http",
        }
    }

    /// One line for the approval prompt.
    pub fn describe(self) -> &'static str {
        match self {
            Capability::WorkspaceRead => "Read files inside the open workspace",
            Capability::WorkspaceWrite => "Create and modify files inside the open workspace",
            Capability::SettingsRead => "Read IDE settings (read-only)",
            Capability::LanguageFeatures => "Provide completions, hovers and diagnostics",
            Capability::Http => "Make HTTP GET requests (SSRF-guarded, host approval applies)",
        }
    }
}
