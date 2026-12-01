//! The pinned sources and which of them are really installed.
//!
//! `third_party/bounty-kb.lock` is embedded at build time, so repository names,
//! commits, licences and the default packs' content hashes never come from the
//! directory being indexed. Opt-in sources are hashed on the user's machine by
//! `cargo xtask setup --only bounty-kb-optin` into `optin.lock`.

use crate::domain::skills::hash::hash_dir;
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

const EMBEDDED_LOCK: &str = include_str!("../../../../../../third_party/bounty-kb.lock");
const OPTIN_LOCK: &str = "optin.lock";
const MAX_RECEIPT_BYTES: u64 = 64 * 1024;
/// Same limits as `xtask/src/kb_check.rs`.
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_FILES: usize = 5_000;
const MAX_TOTAL_BYTES: u64 = 96 * 1024 * 1024;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Source {
    pub name: String,
    pub repo: String,
    pub commit: String,
    pub license: String,
    pub attribution: String,
    pub optin: bool,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Deserialize)]
struct Lock {
    sources: Vec<Source>,
}

pub fn embedded_sources() -> Vec<Source> {
    serde_json::from_str::<Lock>(EMBEDDED_LOCK)
        .map(|l| l.sources)
        .unwrap_or_default()
}

/// A source whose checkout exists and has a hash it must match.
#[derive(Debug, Clone)]
pub struct Installed {
    pub source: Source,
    pub dir: PathBuf,
    pub sha256: String,
}

fn optin_hash(receipt: &Value, source: &Source) -> Option<String> {
    let entry = &receipt[source.name.as_str()];
    (entry["commit"].as_str() == Some(source.commit.as_str()))
        .then(|| entry["sha256"].as_str().map(str::to_string))
        .flatten()
}

/// Sources fetched under `kb_dir`. One that was never fetched is simply absent;
/// one that is present without a recorded hash is reported and not used.
pub fn installed(kb_dir: &Path, sources: &[Source]) -> (Vec<Installed>, Vec<String>) {
    let receipt: Value = core_kit::read_text_capped(&kb_dir.join(OPTIN_LOCK), MAX_RECEIPT_BYTES)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let (mut found, mut problems) = (Vec::new(), Vec::new());
    for source in sources {
        let dir = kb_dir.join(&source.name);
        if !dir.is_dir() {
            continue;
        }
        let expected = if source.optin {
            optin_hash(&receipt, source)
        } else {
            source.sha256.clone()
        };
        match expected {
            Some(sha256) => found.push(Installed {
                source: source.clone(),
                dir,
                sha256,
            }),
            None => problems.push(format!(
                "{}: no recorded hash for commit {}; re-run `cargo xtask setup --only {}`",
                source.name,
                source.commit,
                if source.optin {
                    "bounty-kb-optin"
                } else {
                    "bounty-kb"
                }
            )),
        }
    }
    (found, problems)
}

#[derive(Default)]
struct Walk {
    markdown: Vec<PathBuf>,
    files: usize,
    bytes: u64,
}

impl Walk {
    /// Collects exactly what `hash_dir` covers (regular files outside any
    /// `.git`), so nothing unhashed can ever be indexed.
    fn visit(&mut self, dir: &Path) -> Result<(), String> {
        for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.file_name() == ".git" {
                continue;
            }
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            let path = entry.path();
            if kind.is_symlink() {
                return Err(format!("symlink: {}", path.display()));
            }
            if kind.is_dir() {
                self.visit(&path)?;
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let len = entry.metadata().map_err(|e| e.to_string())?.len();
            self.files += 1;
            self.bytes += len;
            if self.files > MAX_FILES || len > MAX_FILE_BYTES || self.bytes > MAX_TOTAL_BYTES {
                return Err(format!("size limits exceeded at {}", path.display()));
            }
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("md"))
            {
                self.markdown.push(path);
            }
        }
        Ok(())
    }
}

/// The source's Markdown files, only if the whole tree is within limits and
/// matches its recorded hash. Limits are checked before anything is read.
pub fn verified_files(installed: &Installed) -> Result<Vec<PathBuf>, String> {
    let name = &installed.source.name;
    let mut walk = Walk::default();
    walk.visit(&installed.dir)
        .map_err(|e| format!("{name}: {e}"))?;
    let got = hash_dir(&installed.dir).map_err(|e| format!("{name}: {e}"))?;
    if got != installed.sha256 {
        return Err(format!(
            "{name}: content does not match its recorded hash (edited or extra files); not indexed"
        ));
    }
    walk.markdown.sort();
    Ok(walk.markdown)
}
