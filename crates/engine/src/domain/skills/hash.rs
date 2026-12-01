//! Content hash of a skill tree.
//!
//! MUST stay byte-for-byte identical to `xtask/src/skills_lock.rs::hash_roots`
//! (a fixed-vector test in both crates pins the algorithm):
//! sha256 over every regular file under the roots, ordered by path relative to
//! `base` (forward slashes), each as `path 0x00 len_u64_be bytes`. `.git` is
//! skipped; a symlink anywhere in the tree is an error, since it could point
//! outside what was hashed.

use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name() == ".git" {
            continue;
        }
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            return Err(io::Error::other(format!(
                "symlink in skill tree: {}",
                entry.path().display()
            )));
        }
        if ft.is_dir() {
            collect(&entry.path(), out)?;
        } else if ft.is_file() {
            out.push(entry.path());
        }
    }
    Ok(())
}

/// Hex sha256 of the files under `base/<root>` for each root. A missing root
/// hashes as empty so the lock can pin "this root does not exist".
pub fn hash_roots(base: &Path, roots: &[&str]) -> io::Result<String> {
    let mut files = Vec::new();
    for r in roots {
        let dir = base.join(r);
        if dir.is_dir() {
            collect(&dir, &mut files)?;
        }
    }
    let mut named: Vec<(String, PathBuf)> = files
        .into_iter()
        .map(|p| {
            let rel = p
                .strip_prefix(base)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            (rel, p)
        })
        .collect();
    named.sort();
    named.dedup_by(|a, b| a.0 == b.0);
    let mut h = Sha256::new();
    for (rel, p) in named {
        let bytes = std::fs::read(&p)?;
        h.update(rel.as_bytes());
        h.update([0u8]);
        h.update((bytes.len() as u64).to_be_bytes());
        h.update(&bytes);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Hash of one skill directory (its whole tree).
pub fn hash_dir(dir: &Path) -> io::Result<String> {
    hash_roots(dir, &["."])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Same vector as the xtask test: pins the algorithm across both crates.
    pub const FIXTURE_HASH: &str =
        "5315fecbd501d7b2ad9922e2b1561c229aa6f0752c331fd6127bce26c89f7b7a";

    pub fn fixture(dir: &Path) {
        std::fs::create_dir_all(dir.join("skills/a")).unwrap();
        std::fs::create_dir_all(dir.join("skills/.git")).unwrap();
        std::fs::write(dir.join("skills/a/SKILL.md"), "alpha").unwrap();
        std::fs::write(dir.join("skills/b.md"), "beta").unwrap();
        std::fs::write(dir.join("skills/.git/ignored"), "x").unwrap();
    }

    #[test]
    fn hash_matches_the_shared_vector_and_detects_edits() {
        let tmp = tempfile::tempdir().unwrap();
        fixture(tmp.path());
        let h = hash_roots(tmp.path(), &["skills", "optional-skills"]).unwrap();
        assert_eq!(h, FIXTURE_HASH);
        std::fs::write(tmp.path().join("skills/a/SKILL.md"), "alpha!").unwrap();
        assert_ne!(
            hash_roots(tmp.path(), &["skills", "optional-skills"]).unwrap(),
            h
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        fixture(tmp.path());
        std::os::unix::fs::symlink("/etc/hosts", tmp.path().join("skills/link.md")).unwrap();
        assert!(hash_roots(tmp.path(), &["skills"]).is_err());
    }
}
