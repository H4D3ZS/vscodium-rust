//! Installed-extension state: `<cache>/installed.json`.
//!
//! `approved` is the exact launch command line the user confirmed. A server is only
//! launchable when the extension is enabled AND its current command equals `approved`,
//! so a changed binary/args after an update asks again.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub id: String,
    pub publisher: String,
    pub version: String,
    pub platform: String,
    /// Directory name under the cache root.
    pub dir: String,
    pub sha256: String,
    pub enabled: bool,
    #[serde(default)]
    pub approved: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Store {
    pub extensions: BTreeMap<String, Entry>,
}

fn file(root: &Path) -> PathBuf {
    root.join("installed.json")
}

impl Store {
    pub fn load(root: &Path) -> Self {
        std::fs::read_to_string(file(root)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        std::fs::create_dir_all(root)?;
        let tmp = root.join("installed.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, file(root))?;
        Ok(())
    }

    pub fn ext_dir(root: &Path, e: &Entry) -> PathBuf {
        root.join(&e.dir)
    }

    fn entry_mut(&mut self, id: &str) -> Result<&mut Entry> {
        self.extensions.get_mut(&id.to_lowercase()).ok_or_else(|| Error::Invalid(format!("{id} is not installed")))
    }

    pub fn set_enabled(&mut self, id: &str, on: bool) -> Result<()> {
        self.entry_mut(id)?.enabled = on;
        Ok(())
    }

    /// Record the user's confirmation of `command_line` for this extension.
    pub fn approve(&mut self, id: &str, command_line: &str) -> Result<()> {
        self.entry_mut(id)?.approved = Some(command_line.to_string());
        Ok(())
    }

    pub fn may_launch(&self, id: &str, command_line: &str) -> bool {
        self.extensions
            .get(&id.to_lowercase())
            .is_some_and(|e| e.enabled && e.approved.as_deref() == Some(command_line))
    }

    /// Remove the entry and its files.
    pub fn uninstall(&mut self, root: &Path, id: &str) -> Result<()> {
        let e = self.extensions.remove(&id.to_lowercase()).ok_or_else(|| Error::Invalid(format!("{id} is not installed")))?;
        // `dir` is written by us; still refuse anything that is not a plain name.
        if e.dir.contains(['/', '\\']) || e.dir.starts_with('.') || e.dir.is_empty() {
            return Err(Error::Unsafe(format!("bad dir {:?}", e.dir)));
        }
        let _ = std::fs::remove_dir_all(root.join(&e.dir));
        self.save(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> Entry {
        Entry { id: "a.b".into(), publisher: "a".into(), version: "1".into(), platform: "universal".into(), dir: "a.b-1".into(), sha256: "0".into(), enabled: true, approved: None }
    }

    #[test]
    fn launch_requires_enabled_and_matching_approval() {
        let mut s = Store::default();
        s.extensions.insert("a.b".into(), entry());
        assert!(!s.may_launch("a.b", "/x/srv"), "not approved yet");
        s.approve("a.b", "/x/srv").unwrap();
        assert!(s.may_launch("A.B", "/x/srv"));
        assert!(!s.may_launch("a.b", "/x/other"), "changed command re-prompts");
        s.set_enabled("a.b", false).unwrap();
        assert!(!s.may_launch("a.b", "/x/srv"));
    }

    #[test]
    fn round_trips_and_uninstalls() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("a.b-1")).unwrap();
        let mut s = Store::default();
        s.extensions.insert("a.b".into(), entry());
        s.save(d.path()).unwrap();
        let mut s = Store::load(d.path());
        s.uninstall(d.path(), "a.b").unwrap();
        assert!(!d.path().join("a.b-1").exists());
        assert!(Store::load(d.path()).extensions.is_empty());
    }
}
