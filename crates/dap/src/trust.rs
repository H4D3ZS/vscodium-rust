//! Approval of workspace-declared launch configs.
//!
//! Same model as workspace MCP servers: opening a repo never runs its code.
//! A `launch.json` entry runs only after the user approves that exact entry;
//! approval is keyed by workspace + name and bound to a hash, so any edit
//! voids it.

use crate::error::Result;
use crate::launch_json::LaunchConfig;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Hash of everything in the entry (every field decides what runs).
pub fn config_hash(cfg: &LaunchConfig) -> String {
    format!("{:x}", Sha256::digest(canonical(&cfg.raw).as_bytes()))
}

/// `serde_json::Map` is ordered by key (no `preserve_order`), so this is stable.
fn canonical(v: &Value) -> String {
    v.to_string()
}

/// What would run, for the confirmation prompt.
pub fn summary(cfg: &LaunchConfig) -> String {
    let prog = cfg.program.as_deref().unwrap_or("<no program>");
    format!("{} {} {}", cfg.kind, prog, cfg.args.join(" ")).trim().to_string()
}

fn ws_key(root: &Path) -> String {
    root.canonicalize().unwrap_or_else(|_| root.to_path_buf()).to_string_lossy().into_owned()
}

/// Stable short id for a workspace path, usable as a file name.
pub fn workspace_id(root: &Path) -> String {
    Sha256::digest(ws_key(root).as_bytes())[..8].iter().map(|b| format!("{b:02x}")).collect()
}

pub struct Approvals {
    path: PathBuf,
}

type Table = BTreeMap<String, BTreeMap<String, String>>;

impl Approvals {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn load(&self) -> Table {
        core_kit::read_text_capped(&self.path, 1024 * 1024)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn is_approved(&self, workspace: &Path, cfg: &LaunchConfig) -> bool {
        self.load().get(&ws_key(workspace)).and_then(|m| m.get(&cfg.name)).is_some_and(|h| *h == config_hash(cfg))
    }

    pub fn approve(&self, workspace: &Path, cfg: &LaunchConfig) -> Result<()> {
        let mut all = self.load();
        all.entry(ws_key(workspace)).or_default().insert(cfg.name.clone(), config_hash(cfg));
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&all)?)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(prog: &str) -> LaunchConfig {
        crate::launch_json::parse(&format!(
            r#"{{"configurations":[{{"name":"a","type":"lldb","request":"launch","program":"{prog}"}}]}}"#
        ))
        .unwrap()
        .remove(0)
    }

    #[test]
    fn approval_is_bound_to_content() {
        let dir = std::env::temp_dir().join(format!("dap-trust-{}", std::process::id()));
        let ap = Approvals::new(dir.join("approvals.json"));
        let ws = dir.join("ws");
        assert!(!ap.is_approved(&ws, &cfg("/bin/a")));
        ap.approve(&ws, &cfg("/bin/a")).unwrap();
        assert!(ap.is_approved(&ws, &cfg("/bin/a")));
        assert!(!ap.is_approved(&ws, &cfg("/bin/b")), "edited entry must need re-approval");
        assert!(!ap.is_approved(&dir.join("other"), &cfg("/bin/a")), "approval is per workspace");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
