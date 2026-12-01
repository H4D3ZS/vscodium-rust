//! `third_party/skills.lock`: pinned commit + content hash of each skills
//! submodule, written at `cargo xtask setup` time and verified by the engine
//! at load (`engine::domain::extensions::skills_lock`).
//!
//! First setup records the hash (trust on first use). Every later setup of the
//! same pinned commit must reproduce it, otherwise setup fails: the checkout
//! was modified, or upstream rewrote history. `--force` re-records after review.

use super::{pinned_sha, Ctx, Outcome};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const LOCK_REL: &str = "third_party/skills.lock";

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name() == ".git" {
            continue;
        }
        let ft = entry.file_type().map_err(|e| e.to_string())?;
        if ft.is_symlink() {
            return Err(format!("symlink in skill tree: {}", entry.path().display()));
        }
        if ft.is_dir() {
            collect(&entry.path(), out)?;
        } else if ft.is_file() {
            out.push(entry.path());
        }
    }
    Ok(())
}

/// Must match `engine::domain::skills::hash::hash_roots` exactly: sha256 over
/// files sorted by relative path, each as `path 0x00 len_u64_be bytes`.
pub fn hash_roots(base: &Path, roots: &[&str]) -> Result<String, String> {
    let mut files = Vec::new();
    for r in roots {
        let dir = base.join(r);
        if dir.is_dir() {
            collect(&dir, &mut files)?;
        }
    }
    let mut named: Vec<(String, PathBuf)> = files
        .into_iter()
        .map(|p| (p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/"), p))
        .collect();
    named.sort();
    named.dedup_by(|a, b| a.0 == b.0);
    let mut h = Sha256::new();
    for (rel, p) in named {
        let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        h.update(rel.as_bytes());
        h.update([0u8]);
        h.update((bytes.len() as u64).to_be_bytes());
        h.update(&bytes);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Record or verify `third_party/<name>` in the lock file.
fn record(ctx: &Ctx, name: &str, roots: &[&str]) -> Result<String, String> {
    let sub = format!("third_party/{name}");
    let commit = pinned_sha(ctx, &sub).ok_or_else(|| format!("{sub} is not pinned in the index"))?;
    let sha256 = hash_roots(&ctx.root.join(&sub), roots)?;
    let path = ctx.root.join(LOCK_REL);
    let mut lock: Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({ "version": 1, "submodules": {} }));
    let prev = lock["submodules"][name].clone();
    if !ctx.force && prev["commit"] == json!(commit) && prev["sha256"] != json!(sha256) {
        return Err(format!(
            "{sub} content hash {sha256} does not match {LOCK_REL} ({}) for the same pinned commit {}: \
             the checkout was modified or upstream changed. Inspect it, then re-run with --force to accept.",
            prev["sha256"].as_str().unwrap_or("?"),
            &commit[..10]
        ));
    }
    lock["submodules"][name] = json!({ "commit": commit, "sha256": sha256, "roots": roots });
    let text = serde_json::to_string_pretty(&lock).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(format!("{LOCK_REL}: {name} @ {} sha256 {}", &commit[..10], &sha256[..12]))
}

/// Wrap a skills setup step: after it succeeded (or was already present),
/// record/verify the lock entry. A mismatch turns the step into a failure.
pub fn with_lock(ctx: &Ctx, name: &str, roots: &[&str], outcome: Outcome) -> Outcome {
    match outcome {
        Outcome::Done(m) | Outcome::Skipped(m) => match record(ctx, name, roots) {
            Ok(note) => Outcome::Done(format!("{m}\n{note}")),
            Err(e) => Outcome::Failed(e),
        },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Same vector as `engine::domain::skills::hash` tests.
    #[test]
    fn hash_matches_engine_vector() {
        let tmp = std::env::temp_dir().join(format!("xtask-skills-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("skills/a")).unwrap();
        std::fs::create_dir_all(tmp.join("skills/.git")).unwrap();
        std::fs::write(tmp.join("skills/a/SKILL.md"), "alpha").unwrap();
        std::fs::write(tmp.join("skills/b.md"), "beta").unwrap();
        std::fs::write(tmp.join("skills/.git/ignored"), "x").unwrap();
        let h = hash_roots(&tmp, &["skills", "optional-skills"]).unwrap();
        assert_eq!(h, "5315fecbd501d7b2ad9922e2b1561c229aa6f0752c331fd6127bce26c89f7b7a");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
