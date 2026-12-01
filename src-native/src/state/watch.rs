//! File-watcher integration: start/stop with the workspace, apply batches to
//! the explorer tree and open tabs, and explorer drag-and-drop moves.

use super::*;
use crate::domain::fs_watch::{ChangeKind, FsBatch};
use crate::domain::fs_watcher::FsWatcher;
use std::collections::BTreeSet;

/// Largest file reloaded or compared after an external change.
const MAX_RELOAD_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictChoice {
    KeepMine,
    TakeTheirs,
}

/// Re-read `dir`'s children into `nodes`, keeping expansion state and loaded
/// subtrees of entries that still exist. `recurse` also refreshes expanded
/// subdirectories.
fn reload_level(nodes: &mut Vec<FileNode>, dir: &Path, recurse: bool, root: &Path) {
    let mut fresh = Vec::new();
    FileNode::populate_tree(dir, &mut fresh, 1);
    if dir != root {
        // The explorer hides dotfiles below the root (see `toggle_expand`).
        fresh.retain(|n| !n.name.starts_with('.'));
    }
    let mut old = std::mem::take(nodes);
    for node in &mut fresh {
        if let Some(i) = old
            .iter()
            .position(|o| o.path == node.path && o.is_dir == node.is_dir)
        {
            let prev = old.swap_remove(i);
            node.is_expanded = prev.is_expanded;
            node.children = prev.children;
        }
    }
    *nodes = fresh;
    if recurse {
        for n in nodes.iter_mut().filter(|n| n.is_dir && n.is_expanded) {
            reload_level(&mut n.children, &PathBuf::from(&n.path), true, root);
        }
    }
}

fn find_dir_mut<'a>(nodes: &'a mut [FileNode], dir: &Path) -> Option<&'a mut FileNode> {
    for n in nodes {
        if Path::new(&n.path) == dir {
            return n.is_dir.then_some(n);
        }
        if n.is_dir && dir.starts_with(&n.path) {
            return find_dir_mut(&mut n.children, dir);
        }
    }
    None
}

/// Refresh just `dir` in the tree. False when `dir` is not loaded (collapsed
/// or unknown), in which case there is nothing to update.
pub fn refresh_dir(tree: &mut Vec<FileNode>, root: &Path, dir: &Path) -> bool {
    if dir == root {
        reload_level(tree, root, false, root);
        return true;
    }
    match find_dir_mut(tree, dir) {
        Some(node) if node.is_expanded => {
            reload_level(&mut node.children, dir, false, root);
            true
        }
        _ => false,
    }
}

/// Replace tab content with `content`, dropping state tied to the old text.
fn reload_clean_tab(tab: &mut OpenTab, content: String) {
    tab.reload_from_content(content);
    tab.model.history = Default::default();
    let row = tab.cursor_row.min(tab.lines.len().saturating_sub(1));
    let col = tab
        .cursor_col
        .min(tab.lines[row].trim_end_matches('\r').chars().count());
    tab.model.set_cursor(row, col);
    tab.sync_from_model();
    tab.conflict = false;
    tab.lsp_dirty_at = Some(std::time::Instant::now());
}

fn read_disk(path: &str) -> Option<String> {
    core_kit::read_text_capped(Path::new(path), MAX_RELOAD_BYTES).ok()
}

impl HadesNativeState {
    /// Watch the current workspace root, replacing any previous watcher.
    pub fn restart_watcher(&mut self) {
        self.stop_watcher();
        if !self.workspace.is_open || !self.workspace.root.is_dir() {
            return;
        }
        match FsWatcher::new(&self.workspace.root) {
            Ok(w) => self.workspace.watcher = Some(Arc::new(w)),
            Err(e) => self.status_message = format!("File watcher unavailable: {e}"),
        }
    }

    /// Stop and drop the watcher. Nothing keeps running afterwards.
    pub fn stop_watcher(&mut self) {
        if let Some(w) = self.workspace.watcher.take() {
            w.stop();
        }
    }

    /// Called from the UI tick. Returns true when something visible changed.
    pub fn poll_fs_changes(&mut self) -> bool {
        let Some(w) = self.workspace.watcher.clone() else {
            return false;
        };
        let batch = w.poll(std::time::Instant::now());
        if batch.changes.is_empty() && !batch.overflow {
            return false;
        }
        self.apply_fs_batch(batch);
        true
    }

    pub fn apply_fs_batch(&mut self, batch: FsBatch) {
        let root = self.workspace.root.clone();
        if batch.overflow {
            reload_level(&mut self.workspace.tree, &root, true, &root);
            let open: Vec<String> = self.open_tab_paths();
            open.iter().for_each(|p| self.external_change(p));
            return;
        }
        let mut dirs = BTreeSet::new();
        for c in &batch.changes {
            if c.kind != ChangeKind::Modify {
                dirs.extend(c.path.parent().map(Path::to_path_buf));
            }
            if c.kind != ChangeKind::Remove {
                self.external_change(&c.path.to_string_lossy());
            }
        }
        for d in dirs {
            refresh_dir(&mut self.workspace.tree, &root, &d);
        }
    }

    fn open_tab_paths(&self) -> Vec<String> {
        let all = self
            .editor
            .tabs
            .iter()
            .chain(self.editor.secondary_tabs.iter());
        all.filter(|t| !t.path.contains("://"))
            .map(|t| t.path.clone())
            .collect()
    }

    /// `path` changed on disk: reload clean tabs, flag dirty ones as conflicted.
    pub(crate) fn external_change(&mut self, path: &str) {
        if !self
            .editor
            .tabs
            .iter()
            .chain(self.editor.secondary_tabs.iter())
            .any(|t| t.path == path)
        {
            return;
        }
        let Some(disk) = read_disk(path) else { return };
        let mut conflicted = false;
        let tabs = self
            .editor
            .tabs
            .iter_mut()
            .chain(self.editor.secondary_tabs.iter_mut());
        for tab in tabs.filter(|t| t.path == path && t.preview.is_none()) {
            if tab.saved_lines.join("\n") == disk {
                continue; // our own save, or no real change
            }
            if !tab.dirty {
                reload_clean_tab(tab, disk.clone());
            } else if tab.lines.join("\n") == disk {
                tab.conflict = false;
            } else if !tab.conflict {
                tab.conflict = true;
                conflicted = true;
            }
        }
        if conflicted {
            let name = Path::new(path)
                .file_name()
                .map_or(path.into(), |n| n.to_string_lossy());
            self.toast_manager
                .push_warning(&format!("{name} changed on disk; you have unsaved edits"));
        }
    }

    /// Resolve the active tab's disk conflict. (Compare is a UI action: it
    /// opens the diff viewer and leaves the conflict pending.)
    pub fn resolve_conflict(&mut self, choice: ConflictChoice) {
        let Some(path) = self
            .active_tab()
            .filter(|t| t.conflict)
            .map(|t| t.path.clone())
        else {
            return;
        };
        let theirs = (choice == ConflictChoice::TakeTheirs)
            .then(|| read_disk(&path))
            .flatten();
        if let Some(tab) = self.active_tab_mut() {
            match theirs {
                Some(text) => reload_clean_tab(tab, text),
                None => tab.conflict = false,
            }
        }
    }

    // ── Explorer drag and drop ──────────────────────────────────────────────

    /// Check a move without doing it; the error is shown to the user.
    pub fn validate_move(src: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
        let name = src.file_name().ok_or("nothing to move")?;
        if !src.exists() || !dest_dir.is_dir() {
            return Err("source or destination no longer exists".into());
        }
        if dest_dir.starts_with(src) {
            return Err("cannot move a folder into itself".into());
        }
        if src.parent() == Some(dest_dir) {
            return Err("already in that folder".into());
        }
        let target = dest_dir.join(name);
        if target.exists() {
            return Err(format!("{} already exists there", target.display()));
        }
        Ok(target)
    }

    /// Ask the user to confirm moving `src` into `dest_dir`.
    pub fn request_move(&mut self, src: PathBuf, dest_dir: PathBuf) {
        match Self::validate_move(&src, &dest_dir) {
            Ok(_) => self.workspace.pending_move = Some((src, dest_dir)),
            Err(e) => self
                .toast_manager
                .push_warning(&format!("Cannot move: {e}")),
        }
    }

    /// Drop of `src` onto `target`: into it when it is a folder, otherwise
    /// into its folder.
    pub fn request_move_onto(&mut self, src: &str, target: &str) {
        let target = PathBuf::from(target);
        let dest = if target.is_dir() {
            target
        } else {
            target.parent().map(Path::to_path_buf).unwrap_or_default()
        };
        self.request_move(PathBuf::from(src), dest);
    }

    pub fn cancel_move(&mut self) {
        self.workspace.pending_move = None;
    }

    /// Perform the confirmed move; open tabs under `src` follow it.
    pub fn confirm_move(&mut self) -> bool {
        let Some((src, dest)) = self.workspace.pending_move.take() else {
            return false;
        };
        let target = match Self::validate_move(&src, &dest) {
            Ok(t) => t,
            Err(e) => {
                self.toast_manager
                    .push_warning(&format!("Cannot move: {e}"));
                return false;
            }
        };
        if let Err(e) = std::fs::rename(&src, &target) {
            self.toast_manager.push_error(&format!("Move failed: {e}"));
            return false;
        }
        self.retarget_tabs(&src, &target);
        let root = self.workspace.root.clone();
        for dir in [src.parent(), Some(dest.as_path())].into_iter().flatten() {
            refresh_dir(&mut self.workspace.tree, &root, dir);
        }
        self.save_session();
        true
    }

    fn retarget_tabs(&mut self, from: &Path, to: &Path) {
        let all = self
            .editor
            .tabs
            .iter_mut()
            .chain(self.editor.secondary_tabs.iter_mut());
        for tab in all {
            if let Ok(rest) = Path::new(&tab.path).strip_prefix(from) {
                let moved = if rest.as_os_str().is_empty() {
                    to.to_path_buf()
                } else {
                    to.join(rest)
                };
                if rest.as_os_str().is_empty() {
                    tab.title = moved
                        .file_name()
                        .map_or(tab.title.clone(), |n| n.to_string_lossy().into());
                }
                tab.path = moved.to_string_lossy().into_owned();
            }
        }
        self.editor.nav.forget(&from.to_string_lossy());
    }
}
