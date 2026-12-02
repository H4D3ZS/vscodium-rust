//! Scope for static reverse-engineering of local files (`re_*` agent tools).
//!
//! A target is allowed when EITHER
//!   1. the user explicitly approved this exact file (opened it in the RE
//!      panel, or approved it in a dialog): keyed by canonical path, size and
//!      mtime, so a swapped file loses its approval; OR
//!   2. the workspace holds an authorized engagement file the operator
//!      approved, and the file lies inside that workspace.
//! The agent cannot approve a file itself. Targets are only ever read.

use super::engagement::LoadedEngagement;
use super::guard::{Guard, HarnessPolicy, Reviewed};
use super::tier::Tier;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const HARNESS_ID: &str = "re-static";

type Stamp = (u64, u64);
static APPROVED: Mutex<Option<HashMap<PathBuf, Stamp>>> = Mutex::new(None);

fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    let mtime = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos() as u64;
    Some((m.len(), mtime))
}

/// Canonical path of an existing regular file; relative paths resolve against `base`.
pub fn resolve(raw: &str, base: &Path) -> Result<PathBuf, String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains('\0') {
        return Err("a file path is required".into());
    }
    let p = Path::new(raw);
    let joined = if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    };
    let canon = std::fs::canonicalize(&joined).map_err(|e| format!("cannot open {raw}: {e}"))?;
    if !canon.is_file() {
        return Err(format!("{} is not a regular file", canon.display()));
    }
    Ok(canon)
}

/// UI action: the user chose this file for analysis. Returns its canonical path.
pub fn approve_file(raw: &str, base: &Path) -> Result<PathBuf, String> {
    let canon = resolve(raw, base)?;
    let st = stamp(&canon).ok_or("cannot stat file")?;
    APPROVED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(canon.clone(), st);
    Ok(canon)
}

pub fn is_file_approved(canon: &Path) -> bool {
    let g = APPROVED.lock().unwrap_or_else(|e| e.into_inner());
    g.as_ref()
        .and_then(|m| m.get(canon))
        .is_some_and(|s| Some(*s) == stamp(canon))
}

/// The engagement-side rules: read-only tools on files inside the workspace.
pub struct ReFilePolicy {
    pub workspace: PathBuf,
}

impl HarnessPolicy for ReFilePolicy {
    fn id(&self) -> &'static str {
        HARNESS_ID
    }
    fn label(&self) -> &'static str {
        "static RE"
    }
    fn review(
        &self,
        _loaded: &LoadedEngagement,
        tool: &str,
        args: Value,
    ) -> Result<Reviewed, String> {
        let tier = match tool {
            "re_annotate" => Tier::Active, // writes the analysis database
            "mobhunt_scan" => Tier::Passive, // static mobile-app analysis, read-only
            t if t.starts_with("re_") => Tier::Passive,
            _ => return Err(format!("'{tool}' is not a static-analysis tool")),
        };
        let path = args
            .get("path")
            .and_then(Value::as_str)
            .ok_or("missing path")?;
        let canon = resolve(path, &self.workspace)?;
        let root = std::fs::canonicalize(&self.workspace).map_err(|e| e.to_string())?;
        if !canon.starts_with(&root) {
            return Err("file is outside the engagement workspace".into());
        }
        Ok(Reviewed {
            args: json!({ "path": canon }),
            tier,
            targets: Vec::new(),
        })
    }
}

/// Decide whether `tool` may analyze `raw`. `Ok` carries the canonical path.
pub fn authorize(
    guard: &Guard,
    workspace: &Path,
    tool: &str,
    raw: &str,
) -> Result<PathBuf, String> {
    let canon = resolve(raw, workspace)?;
    if is_file_approved(&canon) {
        return Ok(canon);
    }
    let loaded = super::engagement::load(workspace);
    let policy = ReFilePolicy {
        workspace: workspace.to_path_buf(),
    };
    match guard.authorize(&policy, &loaded, workspace, tool, json!({ "path": canon })) {
        Ok(_) => Ok(canon),
        Err(why) => Err(format!(
            "{} is not an authorized target ({why}). Ask the user to open it in the Reverse Engineering panel \
             (that approves this exact file) or to approve a workspace engagement.",
            canon.display()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unapproved_file_is_refused_and_approval_is_per_file_and_stamped() {
        let ws = tempfile::tempdir().unwrap();
        let f = ws.path().join("a.bin");
        let g = ws.path().join("b.bin");
        std::fs::write(&f, b"one").unwrap();
        std::fs::write(&g, b"two").unwrap();
        let guard = Guard::default();
        let err = authorize(&guard, ws.path(), "re_inspect", "a.bin").unwrap_err();
        assert!(err.contains("not an authorized target"), "{err}");
        approve_file("a.bin", ws.path()).unwrap();
        assert!(authorize(&guard, ws.path(), "re_inspect", "a.bin").is_ok());
        assert!(authorize(&guard, ws.path(), "re_inspect", "b.bin").is_err());
        std::fs::write(&f, b"changed contents").unwrap(); // size changes: approval is void
        assert!(authorize(&guard, ws.path(), "re_inspect", "a.bin").is_err());
    }

    #[test]
    fn resolve_rejects_directories_and_missing() {
        let ws = tempfile::tempdir().unwrap();
        assert!(resolve(".", ws.path()).is_err());
        assert!(resolve("nope", ws.path()).is_err());
        assert!(resolve("", ws.path()).is_err());
    }

    #[test]
    fn policy_rejects_files_outside_the_workspace_and_foreign_tools() {
        let ws = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let f = outside.path().join("x");
        std::fs::write(&f, b"x").unwrap();
        let loaded = super::super::engagement::parse(
            "program = \"p\"\nauthorized = true\nin_scope = [\"example.com\"]\n",
        )
        .unwrap();
        let pol = ReFilePolicy {
            workspace: ws.path().to_path_buf(),
        };
        assert!(pol
            .review(&loaded, "re_inspect", json!({ "path": f }))
            .unwrap_err()
            .contains("outside"));
        assert!(pol.review(&loaded, "run_command", json!({})).is_err());
        let inside = ws.path().join("y");
        std::fs::write(&inside, b"y").unwrap();
        let ok = pol
            .review(&loaded, "re_annotate", json!({ "path": inside }))
            .unwrap();
        assert_eq!(ok.tier, Tier::Active);
    }
}
