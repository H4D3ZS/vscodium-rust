//! Debounce, ignore rules and the live watcher.

use super::fs_watch::*;
use super::fs_watcher::FsWatcher;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn tmp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "vscodium-fswatch-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

#[test]
fn a_burst_on_one_path_becomes_one_change_after_the_quiet_window() {
    let mut d = Debouncer::new(Duration::from_millis(100), 64);
    let t0 = Instant::now();
    let p = PathBuf::from("/w/a.rs");
    for i in 0..10 {
        d.push(
            p.clone(),
            ChangeKind::Modify,
            t0 + Duration::from_millis(i * 20),
        );
    }
    // 100 ms after the *last* event, not the first.
    assert!(d
        .drain_ready(t0 + Duration::from_millis(250))
        .changes
        .is_empty());
    let b = d.drain_ready(t0 + Duration::from_millis(300));
    assert_eq!(
        b.changes,
        vec![FsChange {
            path: p,
            kind: ChangeKind::Modify
        }]
    );
    assert!(!b.overflow);
    assert!(d.is_empty());
}

#[test]
fn create_then_remove_cancels_and_remove_then_create_is_a_modify() {
    let mut d = Debouncer::new(Duration::ZERO, 64);
    let t = Instant::now();
    d.push("/w/tmp".into(), ChangeKind::Create, t);
    d.push("/w/tmp".into(), ChangeKind::Remove, t);
    d.push("/w/save".into(), ChangeKind::Remove, t);
    d.push("/w/save".into(), ChangeKind::Create, t);
    d.push("/w/new".into(), ChangeKind::Create, t);
    d.push("/w/new".into(), ChangeKind::Modify, t);
    let b = d.drain_ready(t);
    let kinds: Vec<_> = b
        .changes
        .iter()
        .map(|c| (c.path.to_str().unwrap().to_string(), c.kind))
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("/w/new".into(), ChangeKind::Create),
            ("/w/save".into(), ChangeKind::Modify)
        ]
    );
}

#[test]
fn the_pending_set_is_capped_and_overflow_asks_for_a_rescan() {
    let mut d = Debouncer::new(Duration::from_secs(60), 8);
    let t = Instant::now();
    for i in 0..1000 {
        d.push(PathBuf::from(format!("/w/f{i}")), ChangeKind::Create, t);
    }
    assert_eq!(d.len(), 8, "memory stays bounded");
    let b = d.drain_ready(t);
    assert!(b.overflow);
    assert_eq!(b.changes.len(), 8, "overflow flushes what is held");
    assert!(!d.drain_ready(t).overflow, "flag is one-shot");
}

#[test]
fn builtin_dirs_and_gitignored_paths_are_ignored() {
    let root = tmp("ignore");
    std::fs::write(root.join(".gitignore"), "*.log\nbuild/\n!keep.log\n").unwrap();
    std::fs::create_dir_all(root.join("build")).unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    let f = WatchFilter::new(&root);
    for ignored in [
        ".git/HEAD",
        "target/debug/x",
        "node_modules/a/b.js",
        "src/target/y",
        "debug.log",
        "build/out.o",
    ] {
        assert!(
            f.ignored(&root.join(ignored)),
            "{ignored} should be ignored"
        );
    }
    for watched in ["src/main.rs", "keep.log", "README.md", ".gitignore"] {
        assert!(
            !f.ignored(&root.join(watched)),
            "{watched} should be watched"
        );
    }
    assert!(
        f.ignored(Path::new("/elsewhere/file")),
        "outside the root is never ours"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Poll until `want` accepts a batch or two seconds pass.
fn wait_for(w: &FsWatcher, want: impl Fn(&FsBatch) -> bool) -> Option<FsBatch> {
    let end = Instant::now() + Duration::from_secs(5);
    let mut all = FsBatch::default();
    while Instant::now() < end {
        let b = w.poll(Instant::now());
        all.changes.extend(b.changes);
        all.overflow |= b.overflow;
        if want(&all) {
            return Some(all);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    None
}

#[test]
fn live_watcher_reports_writes_and_skips_ignored_dirs() {
    let root = tmp("live");
    std::fs::create_dir_all(root.join("target")).unwrap();
    let w = FsWatcher::with_window(&root, Duration::from_millis(60)).unwrap();
    std::fs::write(root.join("target/junk.bin"), "x").unwrap();
    std::fs::write(root.join("seen.txt"), "hello").unwrap();
    let batch = wait_for(&w, |b| {
        b.changes.iter().any(|c| c.path.ends_with("seen.txt"))
    })
    .expect("write was reported");
    assert!(batch
        .changes
        .iter()
        .all(|c| !c.path.starts_with(root.join("target"))));
    w.stop();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn live_watcher_sees_files_in_directories_created_later() {
    let root = tmp("newdir");
    let w = FsWatcher::with_window(&root, Duration::from_millis(60)).unwrap();
    std::fs::create_dir_all(root.join("sub")).unwrap();
    let _ = wait_for(&w, |b| b.changes.iter().any(|c| c.path.ends_with("sub")));
    std::fs::write(root.join("sub/deep.txt"), "x").unwrap();
    assert!(wait_for(&w, |b| b
        .changes
        .iter()
        .any(|c| c.path.ends_with("deep.txt")))
    .is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_stopped_watcher_delivers_nothing() {
    let root = tmp("stop");
    let w = FsWatcher::with_window(&root, Duration::ZERO).unwrap();
    w.stop();
    assert!(w.is_stopped());
    std::fs::write(root.join("late.txt"), "x").unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let b = w.poll(Instant::now());
    assert!(b.changes.is_empty() && !b.overflow);
    w.stop(); // idempotent
    let _ = std::fs::remove_dir_all(&root);
}
