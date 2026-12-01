//! The live watcher: `notify` events -> capped queue -> filter -> debouncer.
//! It owns no thread of its own (notify's backend thread dies with the
//! `RecommendedWatcher`), so dropping or `stop()`ping it leaves nothing running.

use super::fs_watch::{ChangeKind, Debouncer, FsBatch, WatchFilter};
use core_kit::CappedLines;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DEBOUNCE: Duration = Duration::from_millis(250);
/// Raw events held between polls; more than this and the poll reports overflow.
const QUEUE_LINES: usize = 4096;
/// Distinct paths held while debouncing.
const PENDING_PATHS: usize = 2048;
/// Directories watched one by one where there is no recursive backend.
const MAX_WATCHED_DIRS: usize = 20_000;

struct Queue {
    lines: Mutex<CappedLines>,
    /// Events pushed since the last drain; more than the lines kept = lost.
    pushed: AtomicUsize,
}

pub struct FsWatcher {
    root: PathBuf,
    watcher: Mutex<Option<RecommendedWatcher>>,
    queue: Arc<Queue>,
    debounce: Mutex<Debouncer>,
    filter: WatchFilter,
    stopped: Arc<AtomicBool>,
}

fn encode(kind: char, path: &Path) -> String {
    format!("{kind}\t{}", path.display())
}

fn decode(line: &str) -> Option<(char, PathBuf)> {
    let (k, p) = line.split_once('\t')?;
    Some((k.chars().next()?, PathBuf::from(p)))
}

impl FsWatcher {
    pub fn new(root: &Path) -> notify::Result<Self> {
        Self::with_window(root, DEBOUNCE)
    }

    pub fn with_window(root: &Path, window: Duration) -> notify::Result<Self> {
        let queue = Arc::new(Queue {
            lines: Mutex::new(CappedLines::with_cap(QUEUE_LINES)),
            pushed: AtomicUsize::new(0),
        });
        let stopped = Arc::new(AtomicBool::new(false));
        let (q, stop) = (queue.clone(), stopped.clone());
        let mut watcher =
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(ev) = res else { return };
                let kind = match ev.kind {
                    EventKind::Create(_) => 'C',
                    EventKind::Remove(_) => 'R',
                    // A rename: the poll decides from whether the path still exists.
                    EventKind::Modify(notify::event::ModifyKind::Name(_)) => 'N',
                    EventKind::Modify(_) | EventKind::Any => 'M',
                    _ => return,
                };
                if let Ok(mut lines) = q.lines.lock() {
                    for p in &ev.paths {
                        lines.push(encode(kind, p));
                        q.pushed.fetch_add(1, Ordering::Relaxed);
                    }
                }
            })?;
        Self::watch_root(&mut watcher, root, &WatchFilter::new(root))?;
        Ok(Self {
            root: root.to_path_buf(),
            watcher: Mutex::new(Some(watcher)),
            queue,
            debounce: Mutex::new(Debouncer::new(window, PENDING_PATHS)),
            filter: WatchFilter::new(root),
            stopped,
        })
    }

    #[cfg(target_os = "linux")]
    fn watch_root(
        w: &mut RecommendedWatcher,
        root: &Path,
        filter: &WatchFilter,
    ) -> notify::Result<()> {
        let mut stack = vec![root.to_path_buf()];
        let mut watched = 0;
        while let Some(dir) = stack.pop() {
            if watched >= MAX_WATCHED_DIRS {
                break;
            }
            w.watch(&dir, RecursiveMode::NonRecursive)?;
            watched += 1;
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let p = e.path();
                if e.file_type().is_ok_and(|t| t.is_dir()) && !filter.ignored(&p) {
                    stack.push(p);
                }
            }
        }
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    fn watch_root(
        w: &mut RecommendedWatcher,
        root: &Path,
        _filter: &WatchFilter,
    ) -> notify::Result<()> {
        let _ = MAX_WATCHED_DIRS;
        w.watch(root, RecursiveMode::Recursive)
    }

    /// Linux watches directories one by one, so a new one must be added.
    fn watch_new_dir(&self, dir: &Path) {
        #[cfg(target_os = "linux")]
        if let Ok(mut g) = self.watcher.lock() {
            if let Some(w) = g.as_mut() {
                let _ = Self::watch_root(w, dir, &self.filter);
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = dir;
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// Stop delivering events and release the OS watcher. Idempotent.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Ok(mut w) = self.watcher.lock() {
            w.take();
        }
        if let Ok(mut q) = self.queue.lines.lock() {
            q.clear();
        }
    }

    /// Move queued raw events through the filter into the debouncer, then
    /// return whatever has been quiet long enough.
    pub fn poll(&self, now: Instant) -> FsBatch {
        if self.is_stopped() {
            return FsBatch::default();
        }
        let (lines, lost) = {
            let Ok(mut q) = self.queue.lines.lock() else {
                return FsBatch::default();
            };
            let pushed = self.queue.pushed.swap(0, Ordering::Relaxed);
            let lines = std::mem::replace(&mut *q, CappedLines::with_cap(QUEUE_LINES)).into_vec();
            (lines.clone(), pushed > lines.len())
        };
        let Ok(mut deb) = self.debounce.lock() else {
            return FsBatch::default();
        };
        for line in &lines {
            let Some((k, path)) = decode(line) else {
                continue;
            };
            if self.filter.ignored(&path) {
                continue;
            }
            let kind = match k {
                'C' => ChangeKind::Create,
                'R' => ChangeKind::Remove,
                'N' if path.exists() => ChangeKind::Create,
                'N' => ChangeKind::Remove,
                _ => ChangeKind::Modify,
            };
            if kind == ChangeKind::Create && path.is_dir() {
                self.watch_new_dir(&path);
            }
            deb.push(path, kind, now);
        }
        let mut batch = deb.drain_ready(now);
        batch.overflow |= lost;
        batch
    }
}

impl Drop for FsWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}
