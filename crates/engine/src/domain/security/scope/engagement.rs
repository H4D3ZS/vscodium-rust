//! The one per-workspace engagement file, `.opencyber/engagement.toml`. Every
//! harness (OpenCyber, claude-bug-bounty, ...) is held to this same file.

use super::matcher::Scope;
use super::tier::Tier;
use serde::Deserialize;
use std::collections::BTreeMap;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const ENGAGEMENT_FILE: &str = ".opencyber/engagement.toml";
const MAX_FILE_BYTES: u64 = 64 * 1024;
const MAX_ID_LEN: usize = 80;

pub const TEMPLATE: &str = r#"# OpenCyber engagement. Only test systems you are explicitly authorized to test.
# The agent cannot use OpenCyber until `authorized = true` AND you approve this
# exact file in the OpenCyber panel. Any edit revokes the approval.

# Server-generated id (eng_YYYYMMDD_<32 hex>). Leave empty at first: approve,
# ask the agent to call oc_engagement_create, paste the id here, approve again.
engagement_id = ""
program = ""

# Set to true only if you hold written authorization for every in-scope target.
authorized = false

# "example.com" (exact host), "*.example.com" (subdomains, not the apex),
# "203.0.113.0/24", "203.0.113.7", or "https://api.example.com/v1/" (URL prefix).
in_scope = []
out_of_scope = []

# Optional. Tiers: passive < active < intrusive < destructive-manual.
# Calls above the cap are refused; destructive-manual is always asked per call.
# max_tier = "intrusive"
# rate_limit_per_min = 60   # per target; the default depends on the tier
# breaker_threshold = 5     # consecutive failures before a harness pauses
# [harness_tier]
# claude-bug-bounty = "active"
"#;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)] // a misspelled `out_of_scope` must not be ignored
pub struct Engagement {
    #[serde(default)]
    pub engagement_id: String,
    pub program: String,
    #[serde(default)]
    pub authorized: bool,
    pub in_scope: Vec<String>,
    #[serde(default)]
    pub out_of_scope: Vec<String>,
    /// Highest tier that runs without a per-call prompt. Destructive-manual
    /// is never covered by this cap: it is always asked, call by call.
    #[serde(default)]
    pub max_tier: Tier,
    /// Lower caps for individual harnesses (`[harness_tier]`).
    #[serde(default)]
    pub harness_tier: BTreeMap<String, Tier>,
    /// Overrides the per-target calls per minute of the tier.
    #[serde(default)]
    pub rate_limit_per_min: Option<u32>,
    /// Consecutive failures that open a harness's circuit breaker.
    #[serde(default)]
    pub breaker_threshold: Option<u32>,
}

impl Engagement {
    /// The tier cap for `harness`: the lower of the global and its own cap.
    pub fn cap_for(&self, harness: &str) -> Tier {
        let own = self.harness_tier.get(harness).copied();
        own.map_or(self.max_tier, |t| t.min(self.max_tier))
    }
}

#[derive(Debug)]
pub struct LoadedEngagement {
    pub engagement: Engagement,
    pub scope: Scope,
    /// SHA-256 of the file bytes; operator approval is pinned to this.
    pub digest: String,
}

pub fn file_path(workspace: &Path) -> PathBuf {
    workspace.join(ENGAGEMENT_FILE)
}

/// Safe to use as a directory name.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn parse(text: &str) -> Result<LoadedEngagement, String> {
    let engagement: Engagement =
        toml::from_str(text).map_err(|e| format!("invalid {ENGAGEMENT_FILE}: {e}"))?;
    if engagement.program.trim().is_empty() {
        return Err("`program` must not be empty".into());
    }
    if engagement.in_scope.is_empty() {
        return Err("`in_scope` must list at least one target".into());
    }
    if !engagement.engagement_id.is_empty() && !is_valid_id(&engagement.engagement_id) {
        return Err("`engagement_id` may only contain letters, digits, '_' and '-'".into());
    }
    let scope = Scope::new(&engagement.in_scope, &engagement.out_of_scope)?;
    let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
    Ok(LoadedEngagement {
        engagement,
        scope,
        digest,
    })
}

pub fn load(workspace: &Path) -> Result<LoadedEngagement, String> {
    let path = file_path(workspace);
    let size = std::fs::metadata(&path)
        .map_err(|_| format!("no engagement file: create {ENGAGEMENT_FILE} in the workspace"))?
        .len();
    if size > MAX_FILE_BYTES {
        return Err(format!(
            "{ENGAGEMENT_FILE} is larger than {MAX_FILE_BYTES} bytes"
        ));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    parse(&text)
}

/// Writes the template if no engagement file exists. Never overwrites.
pub fn write_template(workspace: &Path) -> std::io::Result<PathBuf> {
    use std::io::Write;
    let path = file_path(workspace);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    file.write_all(TEMPLATE.as_bytes())?;
    Ok(path)
}
