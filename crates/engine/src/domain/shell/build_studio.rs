//! Build Studio configuration and download-name sanitising.
//!
//! Moved out of `panels/build_studio.rs`, which keeps the bridge calls and the
//! rendering. See the parent module for why.

use crate::domain::services::build_bridge as bb;

#[derive(Clone, Debug)]
pub struct BuildStudioFields {
    pub bridge_url: String,
    pub api_key: String,
    pub prompt: String,
    /// Project being edited; `None` scaffolds a new one.
    pub project_id: Option<String>,
}

impl Default for BuildStudioFields {
    fn default() -> Self {
        Self {
            bridge_url: String::new(),
            // A token in the environment is the one place it can come from
            // without being written to disk.
            api_key: std::env::var("BUILD_BRIDGE_TOKEN").unwrap_or_default(),
            prompt: String::new(),
            project_id: None,
        }
    }
}

impl BuildStudioFields {
    pub fn configured(&self) -> bool {
        !self.bridge_url.trim().is_empty() && !self.api_key.trim().is_empty()
    }
}

/// Results produced by background work.
#[derive(Clone, Default)]
pub struct Run {
    pub building: bool,
    /// Phase ticks, newest last.
    pub phases: Vec<String>,
    pub result: Option<bb::BuildResult>,
    pub error: Option<String>,
    pub hint: Option<String>,
    pub projects: Vec<bb::Project>,
    pub status: String,
}

/// Keep a downloaded filename to safe characters.
pub fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let trimmed = cleaned.trim_matches('-').to_string();
    if trimmed.is_empty() { "project".to_string() } else { trimmed }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_needs_both_endpoint_and_key() {
        let mut f = BuildStudioFields { api_key: String::new(), ..Default::default() };
        assert!(!f.configured());
        f.bridge_url = "https://b".into();
        assert!(!f.configured());
        f.api_key = "k".into();
        assert!(f.configured());
        // Whitespace is not configuration.
        f.api_key = "   ".into();
        assert!(!f.configured());
    }

    #[test]
    fn download_names_are_filesystem_safe() {
        assert_eq!(sanitize("Tip Calculator"), "Tip-Calculator");
        assert_eq!(sanitize("../../etc/passwd"), "etc-passwd");
        assert_eq!(sanitize("!!!"), "project");
        assert_eq!(sanitize(""), "project");
    }
}
