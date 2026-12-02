//! State-level navigation and watcher behaviour on real temp files.

use super::*;
use crate::domain::fs_watch::{ChangeKind, FsBatch, FsChange};
use std::path::PathBuf;

fn setup(tag: &str) -> (HadesNativeState, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "vscodium-nav-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let mut state = HadesNativeState::new();
    state.session_dir = Some(dir.join(".session"));
    state.editor.tabs.clear();
    state.editor.active_idx = None;
    state.workspace.is_open = true;
    state.workspace.root = dir.clone();
    (state, dir)
}

fn file(dir: &Path, name: &str, text: &str) -> String {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p.to_string_lossy().into_owned()
}

fn change(path: &str, kind: ChangeKind) -> FsBatch {
    FsBatch {
        changes: vec![FsChange {
            path: path.into(),
            kind,
        }],
        overflow: false,
    }
}

#[test]
fn back_and_forward_return_to_files_and_lines() {
    let (mut s, dir) = setup("hist");
    let (a, b) = (file(&dir, "a.rs", "1\n2\n3\n4"), file(&dir, "b.rs", "x\ny"));
    s.open_file(&a);
    s.active_tab_mut().unwrap().model.set_cursor(3, 0);
    s.active_tab_mut().unwrap().cursor_row = 3;
    s.open_file(&b);
    assert_eq!(s.active_tab().unwrap().path, b);
    assert!(s.nav_back());
    let t = s.active_tab().unwrap();
    assert_eq!((t.path.as_str(), t.cursor_row), (a.as_str(), 3));
    assert!(s.nav_forward());
    assert_eq!(s.active_tab().unwrap().path, b);
    assert!(!s.nav_forward(), "nothing further forward");
    assert_eq!(
        s.editor.tabs.len(),
        2,
        "replaying history opens no duplicate tabs"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn back_skips_files_deleted_since() {
    let (mut s, dir) = setup("gone");
    let (a, b) = (file(&dir, "a.rs", "a"), file(&dir, "b.rs", "b"));
    s.open_file(&a);
    s.open_file(&b);
    std::fs::remove_file(&a).unwrap();
    assert!(!s.nav_back());
    assert_eq!(s.active_tab().unwrap().path, b);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reopen_closed_tab_restores_position_cursor_and_pin() {
    let (mut s, dir) = setup("reopen");
    let paths: Vec<String> = ["a.rs", "b.rs", "c.rs"]
        .iter()
        .map(|n| file(&dir, n, "l0\nl1\nl2"))
        .collect();
    paths.iter().for_each(|p| s.open_file(p));
    s.select_tab(1);
    s.active_tab_mut().unwrap().cursor_row = 2;
    s.active_tab_mut().unwrap().cursor_col = 1;
    s.pin_tab(1);
    s.close_tab(1);
    assert_eq!(s.editor.tabs.len(), 2);
    assert!(s.reopen_closed_tab());
    assert_eq!(s.editor.tabs[1].path, paths[1], "back in its old slot");
    assert_eq!(s.editor.active_idx, Some(1));
    let t = s.active_tab().unwrap();
    assert_eq!((t.cursor_row, t.cursor_col, t.is_pinned), (2, 1, true));
    assert!(!s.reopen_closed_tab(), "stack is empty again");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reopen_skips_deleted_files_and_pops_newest_first() {
    let (mut s, dir) = setup("reopen2");
    let (a, b) = (file(&dir, "a.rs", "a"), file(&dir, "b.rs", "b"));
    s.open_file(&a);
    s.open_file(&b);
    s.close_tab(1);
    s.close_tab(0);
    std::fs::remove_file(&a).unwrap();
    assert!(s.reopen_closed_tab());
    assert_eq!(s.active_tab().unwrap().path, b);
    assert!(!s.reopen_closed_tab(), "the deleted file is gone for good");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn move_tab_reorders_and_keeps_the_active_tab_active() {
    let (mut s, dir) = setup("move");
    let paths: Vec<String> = ["a", "b", "c", "d"]
        .iter()
        .map(|n| file(&dir, n, n))
        .collect();
    paths.iter().for_each(|p| s.open_file(p));
    s.select_tab(1);
    assert!(s.move_tab(3, 0));
    let order: Vec<&str> = s.editor.tabs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(order, ["d", "a", "b", "c"]);
    assert_eq!(
        s.active_tab().unwrap().title,
        "b",
        "active tab followed the shuffle"
    );
    assert!(s.move_tab(2, 3));
    assert_eq!(s.active_tab().unwrap().title, "b");
    assert!(!s.move_tab(1, 1) && !s.move_tab(0, 9));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn line_ops_mark_the_tab_dirty_and_a_noop_does_not() {
    let (mut s, dir) = setup("lineop");
    let a = file(&dir, "a.rs", "a\nb");
    s.open_file(&a);
    assert!(!s.line_op(LineOp::MoveUp), "first line cannot move up");
    assert!(!s.active_tab().unwrap().dirty);
    assert!(s.line_op(LineOp::MoveDown));
    assert!(s.active_tab().unwrap().dirty);
    assert_eq!(s.active_tab().unwrap().lines, ["b", "a"]);
    assert!(s.line_op(LineOp::ToggleComment));
    assert_eq!(s.active_tab().unwrap().lines[1], "// a");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn external_change_reloads_a_clean_tab() {
    let (mut s, dir) = setup("reload");
    let a = file(&dir, "a.rs", "old");
    s.open_file(&a);
    std::fs::write(&a, "new\ntext").unwrap();
    s.apply_fs_batch(change(&a, ChangeKind::Modify));
    let t = s.active_tab().unwrap();
    assert_eq!(t.lines, ["new", "text"]);
    assert!(!t.dirty && !t.conflict);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn external_change_on_a_dirty_tab_is_a_conflict_not_a_reload() {
    let (mut s, dir) = setup("conflict");
    let a = file(&dir, "a.rs", "base");
    s.open_file(&a);
    s.active_tab_mut().unwrap().insert_char('!');
    std::fs::write(&a, "theirs").unwrap();
    s.apply_fs_batch(change(&a, ChangeKind::Modify));
    let t = s.active_tab().unwrap();
    assert!(t.conflict && t.dirty);
    assert_eq!(t.lines, ["!base"], "unsaved edits survive");
    assert!(s.active_tab_mut().unwrap().save_to_disk().is_err());
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "theirs");

    s.resolve_conflict(ConflictChoice::KeepMine);
    assert!(!s.active_tab().unwrap().conflict);
    assert_eq!(s.active_tab().unwrap().lines, ["!base"]);

    s.apply_fs_batch(change(&a, ChangeKind::Modify));
    assert!(
        s.active_tab().unwrap().conflict,
        "a later change conflicts again"
    );
    s.resolve_conflict(ConflictChoice::TakeTheirs);
    let t = s.active_tab().unwrap();
    assert_eq!(t.lines, ["theirs"]);
    assert!(!t.dirty && !t.conflict);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn our_own_save_is_not_an_external_change() {
    let (mut s, dir) = setup("selfsave");
    let a = file(&dir, "a.rs", "base");
    s.open_file(&a);
    s.active_tab_mut().unwrap().insert_char('!');
    s.active_tab_mut().unwrap().save_to_disk().unwrap();
    s.active_tab_mut().unwrap().insert_char('?');
    s.apply_fs_batch(change(&a, ChangeKind::Modify));
    let t = s.active_tab().unwrap();
    assert!(!t.conflict, "the event for our own write is ignored");
    assert_eq!(t.lines, ["!?base"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tree_refreshes_incrementally_keeping_expansion() {
    let (mut s, dir) = setup("tree");
    std::fs::create_dir_all(dir.join("src/inner")).unwrap();
    file(&dir, "src/a.rs", "");
    s.refresh_file_tree();
    {
        let src = s
            .workspace
            .tree
            .iter_mut()
            .find(|n| n.name == "src")
            .unwrap();
        src.is_expanded = true;
        FileNode::populate_tree(&dir.join("src"), &mut src.children, 1);
    }
    let new = file(&dir, "src/b.rs", "");
    s.apply_fs_batch(change(&new, ChangeKind::Create));
    let src = s.workspace.tree.iter().find(|n| n.name == "src").unwrap();
    assert!(src.is_expanded);
    assert!(src.children.iter().any(|n| n.name == "b.rs"));
    std::fs::remove_file(dir.join("src/a.rs")).unwrap();
    s.apply_fs_batch(change(
        &dir.join("src/a.rs").to_string_lossy(),
        ChangeKind::Remove,
    ));
    let src = s.workspace.tree.iter().find(|n| n.name == "src").unwrap();
    assert!(!src.children.iter().any(|n| n.name == "a.rs"));
    // A change in a collapsed or unknown folder is a no-op rather than an error.
    std::fs::create_dir_all(dir.join("elsewhere/deep")).unwrap();
    s.apply_fs_batch(change(
        &dir.join("elsewhere/deep/x").to_string_lossy(),
        ChangeKind::Create,
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_workspace_stops_and_drops_the_old_watcher() {
    let (mut s, dir) = setup("switch");
    let other = dir.join("other");
    std::fs::create_dir_all(&other).unwrap();
    s.restart_watcher();
    let first = s.workspace.watcher.clone().expect("watcher started");
    let weak = Arc::downgrade(&first);
    drop(first);
    s.workspace.root = other.clone();
    s.restart_watcher();
    assert!(
        weak.upgrade().is_none(),
        "old watcher was dropped, not leaked"
    );
    let second = s.workspace.watcher.clone().unwrap();
    assert_eq!(second.root(), other);
    drop(second);
    let weak2 = Arc::downgrade(s.workspace.watcher.as_ref().unwrap());
    s.workspace.is_open = false;
    s.restart_watcher();
    assert!(s.workspace.watcher.is_none());
    assert!(weak2.upgrade().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn explorer_move_needs_confirmation_and_open_tabs_follow() {
    let (mut s, dir) = setup("dnd");
    std::fs::create_dir_all(dir.join("dest")).unwrap();
    let a = file(&dir, "a.rs", "a");
    s.open_file(&a);
    s.request_move_onto(&a, &dir.join("dest").to_string_lossy());
    assert!(s.workspace.pending_move.is_some());
    assert!(Path::new(&a).exists(), "nothing moves before confirmation");
    s.cancel_move();
    assert!(s.workspace.pending_move.is_none() && Path::new(&a).exists());

    s.request_move_onto(&a, &dir.join("dest").to_string_lossy());
    assert!(s.confirm_move());
    assert!(!Path::new(&a).exists() && dir.join("dest/a.rs").exists());
    assert_eq!(
        s.editor.tabs[0].path,
        dir.join("dest/a.rs").to_string_lossy()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn explorer_move_refuses_bad_targets() {
    let (mut s, dir) = setup("dnd-bad");
    std::fs::create_dir_all(dir.join("d/inner")).unwrap();
    file(&dir, "d/x.rs", "");
    file(&dir, "x.rs", "");
    let d = dir.join("d");
    s.request_move(d.clone(), d.join("inner"));
    assert!(s.workspace.pending_move.is_none(), "folder into itself");
    s.request_move(d.join("x.rs"), d.clone());
    assert!(s.workspace.pending_move.is_none(), "already there");
    s.request_move(dir.join("x.rs"), d.clone());
    assert!(s.workspace.pending_move.is_none(), "name collision");
    let _ = std::fs::remove_dir_all(&dir);
}
