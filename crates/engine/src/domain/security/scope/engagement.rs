//! The one per-workspace engagement file, `.opencyber/engagement.toml`. Every
//! harness (OpenCyber, claude-bug-bounty, ...) is held to this same file.

use super::matcher::Scope;
use super::tier::Tier;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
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
    /// True for the global operator scope (operator-curated "my programs"),
    /// which is trusted without a per-session approval click. A per-workspace
    /// engagement is never trusted — it still requires the operator to approve.
    pub trusted: bool,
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
        trusted: false,
    })
}

/// `<config dir>/vscodium-rust/authorized_scope.toml` — the operator's global,
/// pre-authorized scope ("my programs"). Applied to any workspace that has no
/// local engagement; curating it is the authorization, so it is trusted without
/// a per-session approval click.
pub fn global_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("vscodium-rust").join("authorized_scope.toml"))
}

/// Loads the per-workspace engagement, falling back to the global operator
/// scope when the workspace has none.
pub fn load(workspace: &Path) -> Result<LoadedEngagement, String> {
    load_with_global(workspace, global_path())
}

/// [`load`] with an explicit global-scope path, for tests.
pub fn load_with_global(
    workspace: &Path,
    global: Option<PathBuf>,
) -> Result<LoadedEngagement, String> {
    let ws = file_path(workspace);
    if ws.exists() {
        return load_path(&ws, false);
    }
    if let Some(g) = global.filter(|g| g.exists()) {
        return load_path(&g, true);
    }
    Err(format!(
        "no engagement file: create {ENGAGEMENT_FILE} in the workspace, or set a global \
         authorized scope in the security panel"
    ))
}

fn load_path(path: &Path, trusted: bool) -> Result<LoadedEngagement, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_FILE_BYTES {
        return Err(format!(
            "{} is larger than {MAX_FILE_BYTES} bytes",
            path.display()
        ));
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut loaded = parse(&text)?;
    loaded.trusted = trusted;
    Ok(loaded)
}

/// Writes the global operator scope from a list of in-scope entries (your
/// programs), replacing any existing one. The write is validated and rejected
/// if empty, since an authorized scope must list at least one target.
pub fn write_global_scope(entries: &[String]) -> Result<PathBuf, String> {
    let path = global_path().ok_or("no config directory for the global scope")?;
    write_global_scope_to(&path, entries)?;
    Ok(path)
}

fn write_global_scope_to(path: &Path, entries: &[String]) -> Result<(), String> {
    let list = entries
        .iter()
        .map(|e| format!("{e:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    let text = format!(
        "# Global operator scope (your pre-authorized programs). Curating this is your\n\
         # authorization; it applies to every workspace with no local engagement file.\n\
         program = \"operator-global\"\nauthorized = true\nin_scope = [{list}]\nout_of_scope = []\n"
    );
    parse(&text)?; // validate (rejects an empty/invalid scope) BEFORE touching the filesystem
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, &text).map_err(|e| e.to_string())
}

/// The in-scope entries of the global operator scope (empty if none/invalid).
pub fn global_entries() -> Vec<String> {
    let Some(path) = global_path() else {
        return Vec::new();
    };
    load_path(&path, true)
        .map(|l| l.engagement.in_scope)
        .unwrap_or_default()
}

fn merge_programs(mut all: Vec<String>, new: &[String]) -> Vec<String> {
    for entry in new {
        let entry = entry.trim().to_string();
        if !entry.is_empty() && !all.contains(&entry) {
            all.push(entry);
        }
    }
    all
}

/// Merges `new` programs into the global operator scope (de-duplicated,
/// order-preserving), writes it, and returns the full in-scope list.
pub fn add_global_programs(new: &[String]) -> Result<Vec<String>, String> {
    let all = merge_programs(global_entries(), new);
    write_global_scope(&all)?;
    Ok(all)
}

/// Removes the global operator scope file, if present.
pub fn clear_global_scope() -> Result<(), String> {
    let Some(path) = global_path() else {
        return Ok(());
    };
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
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

#[cfg(test)]
mod tests {
    use super::super::guard::{Guard, HarnessPolicy, Reviewed};
    use super::super::tier::Tier;
    use super::*;
    use serde_json::{json, Value};

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn falls_back_to_global_scope_when_the_workspace_has_none() {
        let ws = tempfile::tempdir().unwrap();
        let cfg = tempfile::tempdir().unwrap();
        let global = cfg.path().join("authorized_scope.toml");
        write(
            &global,
            "program = \"g\"\nauthorized = true\nin_scope = [\"*.example.com\"]\n",
        );
        let loaded = load_with_global(ws.path(), Some(global)).unwrap();
        assert!(loaded.trusted);
        assert!(loaded.scope.check_enumeration("example.com").is_ok());
    }

    #[test]
    fn a_workspace_engagement_wins_and_stays_untrusted() {
        let ws = tempfile::tempdir().unwrap();
        write(
            &file_path(ws.path()),
            "program = \"w\"\nauthorized = true\nin_scope = [\"*.local.test\"]\n",
        );
        let global = ws.path().join("other_scope.toml");
        write(
            &global,
            "program = \"g\"\nauthorized = true\nin_scope = [\"*.example.com\"]\n",
        );
        let loaded = load_with_global(ws.path(), Some(global)).unwrap();
        assert!(!loaded.trusted);
        assert!(loaded.scope.check_enumeration("local.test").is_ok());
    }

    #[test]
    fn write_global_scope_rejects_empty_without_touching_the_filesystem() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("authorized_scope.toml");
        assert!(write_global_scope_to(&path, &[]).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn write_then_load_global_round_trips_as_trusted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("authorized_scope.toml");
        write_global_scope_to(&path, &["*.example.com".to_string()]).unwrap();
        let ws = tempfile::tempdir().unwrap();
        let loaded = load_with_global(ws.path(), Some(path)).unwrap();
        assert!(loaded.trusted);
    }

    #[test]
    fn merge_programs_dedups_trims_and_preserves_order() {
        let got = merge_programs(
            vec!["*.a.com".into(), "*.b.io".into()],
            &["*.b.io".to_string(), " *.c.net ".to_string(), String::new()],
        );
        assert_eq!(got, vec!["*.a.com", "*.b.io", "*.c.net"]);
    }

    struct TestPolicy;
    impl HarnessPolicy for TestPolicy {
        fn id(&self) -> &'static str {
            "test"
        }
        fn label(&self) -> &'static str {
            "test"
        }
        fn review(&self, _l: &LoadedEngagement, _t: &str, args: Value) -> Result<Reviewed, String> {
            Ok(Reviewed {
                args,
                tier: Tier::Passive,
                targets: vec![],
            })
        }
    }

    fn eng(trusted: bool) -> LoadedEngagement {
        let mut e =
            parse("program = \"p\"\nauthorized = true\nin_scope = [\"*.example.com\"]\n").unwrap();
        e.trusted = trusted;
        e
    }

    #[test]
    fn trusted_scope_skips_approval_but_untrusted_still_needs_it() {
        let guard = Guard::default();
        let ws = std::env::temp_dir();
        let trusted: Result<LoadedEngagement, String> = Ok(eng(true));
        assert!(guard
            .authorize(&TestPolicy, &trusted, &ws, "t", json!({}))
            .is_ok());
        let untrusted: Result<LoadedEngagement, String> = Ok(eng(false));
        assert!(guard
            .authorize(&TestPolicy, &untrusted, &ws, "t", json!({}))
            .is_err());
    }
}
