//! Back/forward navigation history across files and jumps, plus the stack of
//! recently closed tabs. Both are bounded.

use std::collections::VecDeque;

const MAX_ENTRIES: usize = 100;
const MAX_CLOSED: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavEntry {
    pub path: String,
    pub row: usize,
    pub col: usize,
}

#[derive(Clone, Debug, Default)]
pub struct NavHistory {
    back: VecDeque<NavEntry>,
    forward: Vec<NavEntry>,
    /// Set while a back/forward jump is replaying, so it is not recorded again.
    pub replaying: bool,
}

impl NavHistory {
    /// Remember `from` as a place to come back to. Clears the forward stack.
    /// A repeat of the newest entry (same file, same row) is dropped.
    pub fn record(&mut self, from: NavEntry) {
        if self.replaying {
            return;
        }
        if self
            .back
            .back()
            .is_some_and(|e| e.path == from.path && e.row == from.row)
        {
            return;
        }
        self.forward.clear();
        self.back.push_back(from);
        if self.back.len() > MAX_ENTRIES {
            self.back.pop_front();
        }
    }

    /// Step back from `current`; returns where to go.
    pub fn back(&mut self, current: NavEntry) -> Option<NavEntry> {
        while let Some(prev) = self.back.pop_back() {
            if prev.path == current.path && prev.row == current.row {
                continue;
            }
            self.forward.push(current);
            return Some(prev);
        }
        None
    }

    /// Step forward from `current`.
    pub fn forward(&mut self, current: NavEntry) -> Option<NavEntry> {
        while let Some(next) = self.forward.pop() {
            if next.path == current.path && next.row == current.row {
                continue;
            }
            self.back.push_back(current);
            return Some(next);
        }
        None
    }

    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Drop entries pointing at `path` (file deleted or moved).
    pub fn forget(&mut self, path: &str) {
        self.back.retain(|e| e.path != path);
        self.forward.retain(|e| e.path != path);
    }
}

/// A tab that was closed, with enough to put it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedTab {
    pub path: String,
    pub row: usize,
    pub col: usize,
    pub index: usize,
    pub pinned: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ClosedTabs(VecDeque<ClosedTab>);

impl ClosedTabs {
    pub fn push(&mut self, tab: ClosedTab) {
        self.0.retain(|t| t.path != tab.path);
        self.0.push_back(tab);
        if self.0.len() > MAX_CLOSED {
            self.0.pop_front();
        }
    }

    pub fn pop(&mut self) -> Option<ClosedTab> {
        self.0.pop_back()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
