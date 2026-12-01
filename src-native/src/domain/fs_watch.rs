//! Pure pieces of the workspace file watcher: which paths to ignore, and a
//! debouncer that folds a burst of raw events into one change per path.
//! Time is passed in, so tests need no sleeping.

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Directories never watched or reported, wherever they appear.
pub const ALWAYS_IGNORED: [&str; 3] = [".git", "target", "node_modules"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Create,
    Modify,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsChange {
    pub path: PathBuf,
    pub kind: ChangeKind,
}

/// What one poll hands back. `overflow` means events were dropped, so the
/// caller must rescan instead of trusting `changes`.
#[derive(Clone, Debug, Default)]
pub struct FsBatch {
    pub changes: Vec<FsChange>,
    pub overflow: bool,
}

pub struct WatchFilter {
    root: PathBuf,
    gitignore: Gitignore,
}

impl WatchFilter {
    pub fn new(root: &Path) -> Self {
        let mut b = GitignoreBuilder::new(root);
        let _ = b.add(root.join(".gitignore"));
        let gitignore = b.build().unwrap_or_else(|_| Gitignore::empty());
        Self {
            root: root.to_path_buf(),
            gitignore,
        }
    }

    pub fn ignored(&self, path: &Path) -> bool {
        let Ok(rel) = path.strip_prefix(&self.root) else {
            return true;
        };
        if rel
            .components()
            .any(|c| ALWAYS_IGNORED.iter().any(|n| c.as_os_str() == *n))
        {
            return true;
        }
        self.gitignore
            .matched_path_or_any_parents(rel, path.is_dir())
            .is_ignore()
    }
}

/// Fold a newer event into an older one for the same path.
fn merge(old: ChangeKind, new: ChangeKind) -> Option<ChangeKind> {
    use ChangeKind::*;
    match (old, new) {
        (Create, Remove) => None,
        (Create, _) => Some(Create),
        (Remove, Create) => Some(Modify),
        (_, Remove) => Some(Remove),
        (Modify, _) => Some(Modify),
        (Remove, _) => Some(Remove),
    }
}

pub struct Debouncer {
    pending: HashMap<PathBuf, (ChangeKind, Instant)>,
    window: Duration,
    cap: usize,
    overflowed: bool,
}

impl Debouncer {
    pub fn new(window: Duration, cap: usize) -> Self {
        Self {
            pending: HashMap::new(),
            window,
            cap: cap.max(1),
            overflowed: false,
        }
    }

    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Record an event. Past `cap` distinct paths new paths are dropped and the
    /// overflow flag is raised.
    pub fn push(&mut self, path: PathBuf, kind: ChangeKind, now: Instant) {
        match self.pending.get(&path).copied() {
            Some((old, _)) => match merge(old, kind) {
                Some(k) => {
                    self.pending.insert(path, (k, now));
                }
                None => {
                    self.pending.remove(&path);
                }
            },
            None if self.pending.len() >= self.cap => self.overflowed = true,
            None => {
                self.pending.insert(path, (kind, now));
            }
        }
    }

    /// Changes quiet for at least the window. On overflow everything pending is
    /// returned at once with the flag set.
    pub fn drain_ready(&mut self, now: Instant) -> FsBatch {
        let overflow = std::mem::take(&mut self.overflowed);
        let window = self.window;
        let ready: Vec<PathBuf> = self
            .pending
            .iter()
            .filter(|(_, (_, seen))| overflow || now.duration_since(*seen) >= window)
            .map(|(p, _)| p.clone())
            .collect();
        let mut changes: Vec<FsChange> = ready
            .into_iter()
            .filter_map(|p| {
                self.pending
                    .remove(&p)
                    .map(|(kind, _)| FsChange { path: p, kind })
            })
            .collect();
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        FsBatch { changes, overflow }
    }
}
