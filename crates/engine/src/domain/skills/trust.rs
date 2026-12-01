//! Per-skill user approval for workspace skills, keyed by content hash.
//!
//! A cloned repository can ship `.claude/skills/*`; none of it is loaded until
//! the user approves that exact content. Editing the skill changes the hash
//! and asks again.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct SkillTrust {
    path: PathBuf,
    approved: BTreeSet<String>,
}

impl SkillTrust {
    /// Load the approvals file; a missing or corrupt file means "none approved".
    pub fn load(path: &Path) -> Self {
        let approved = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<BTreeSet<String>>(&t).ok())
            .unwrap_or_default();
        Self {
            path: path.to_path_buf(),
            approved,
        }
    }

    /// The per-user store next to the other IDE state.
    pub fn default_store() -> Self {
        Self::load(&crate::ide_shell::hades_home().join("skill_approvals.json"))
    }

    pub fn is_approved(&self, hash: &str) -> bool {
        self.approved.contains(hash)
    }

    /// Record an approval and persist it.
    pub fn approve(&mut self, hash: &str) -> io::Result<()> {
        self.approved.insert(hash.to_string());
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(&self.approved).map_err(io::Error::other)?;
        std::fs::write(&self.path, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_persists_and_is_per_hash() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("skill_approvals.json");
        let mut t = SkillTrust::load(&p);
        assert!(!t.is_approved("abc"));
        t.approve("abc").unwrap();
        let again = SkillTrust::load(&p);
        assert!(again.is_approved("abc") && !again.is_approved("abd"));
    }
}
