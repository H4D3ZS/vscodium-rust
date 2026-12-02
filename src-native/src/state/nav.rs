//! Editor navigation on the app state: back/forward history, line operations,
//! expand/shrink selection, reopen closed tab and tab reordering. The planning
//! logic is pure and lives in `crate::editor::*`; this wires it to the tabs.

use super::*;
use crate::editor::engine::cursor::{Position, Selection};
use crate::editor::line_edit::{self, strip};
use crate::editor::nav_history::{ClosedTab, NavEntry};
use crate::editor::selection_expand::{char_to_utf16, expand, utf16_to_char};
use crate::editor::{comment, line_ops};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineOp {
    MoveUp,
    MoveDown,
    CopyUp,
    CopyDown,
    Delete,
    Join,
    Indent,
    Outdent,
    ToggleComment,
    Sort(crate::editor::sort_lines::SortLines),
}

/// Wait this long for a language server's `selectionRange` before falling back.
const LSP_SELECTION_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(300);

fn is_file_tab(tab: &OpenTab) -> bool {
    !tab.is_settings && !tab.path.contains("://")
}

impl HadesNativeState {
    // ── Back / forward ──────────────────────────────────────────────────────

    fn nav_here(&self) -> Option<NavEntry> {
        let tab = self.active_tab().filter(|t| is_file_tab(t))?;
        Some(NavEntry {
            path: tab.path.clone(),
            row: tab.cursor_row,
            col: tab.cursor_col,
        })
    }

    /// Remember the current position before a jump away from it.
    pub fn nav_record(&mut self) {
        if let Some(here) = self.nav_here() {
            self.editor.nav.record(here);
        }
    }

    fn nav_goto(&mut self, to: &NavEntry) {
        self.editor.nav.replaying = true;
        self.open_file(&to.path);
        if let Some(tab) = self.active_tab_mut().filter(|t| t.path == to.path) {
            let row = to.row.min(tab.lines.len().saturating_sub(1));
            tab.cursor_row = row;
            tab.cursor_col = to.col;
            tab.model.set_cursor(row, to.col);
            tab.scroll_row = row.saturating_sub(10);
        }
        self.editor.nav.replaying = false;
    }

    pub fn nav_back(&mut self) -> bool {
        self.nav_step(false)
    }

    pub fn nav_forward(&mut self) -> bool {
        self.nav_step(true)
    }

    fn nav_step(&mut self, forward: bool) -> bool {
        let here = self.nav_here().unwrap_or(NavEntry {
            path: String::new(),
            row: 0,
            col: 0,
        });
        loop {
            let next = if forward {
                self.editor.nav.forward(here.clone())
            } else {
                self.editor.nav.back(here.clone())
            };
            let Some(next) = next else { return false };
            if Path::new(&next.path).is_file() {
                self.nav_goto(&next);
                return true;
            }
            self.editor.nav.forget(&next.path);
        }
    }

    // ── Line operations ─────────────────────────────────────────────────────

    /// Apply `op` to the active editor. Returns whether the text changed.
    pub fn line_op(&mut self, op: LineOp) -> bool {
        let Some(tab) = self.active_tab_mut().filter(|t| {
            t.preview.is_none()
                && (is_file_tab(t) || t.is_untitled() && matches!(op, LineOp::Sort(_)))
        }) else {
            return false;
        };
        let sel = tab.model.cursors.primary;
        let tab_size = tab.model.tab_size;
        let lines = &tab.lines;
        let edit = match op {
            LineOp::MoveUp => line_ops::move_lines(lines, sel, true),
            LineOp::MoveDown => line_ops::move_lines(lines, sel, false),
            LineOp::CopyUp => Some(line_ops::copy_lines(lines, sel, true)),
            LineOp::CopyDown => Some(line_ops::copy_lines(lines, sel, false)),
            LineOp::Delete => Some(line_ops::delete_lines(lines, sel)),
            LineOp::Join => line_ops::join_lines(lines, sel),
            LineOp::Indent | LineOp::Outdent => line_ops::shift_indent_with_style(
                lines,
                sel,
                tab_size,
                op == LineOp::Outdent,
                tab.model.indent_with_spaces,
            ),
            LineOp::Sort(mode) => crate::editor::sort_lines::prepare(lines, sel, mode),
            LineOp::ToggleComment => comment::toggle_comment(lines, sel, &tab.model.language),
        };
        let Some(edit) = edit else { return false };
        let changed = line_edit::apply(&mut tab.model, &edit);
        if changed {
            tab.dirty = true;
        }
        tab.sync_from_model();
        changed
    }

    // ── Expand / shrink selection ───────────────────────────────────────────

    /// Ranges the language server offers around the selection start, as editor
    /// selections. Empty with no server or no answer.
    fn lsp_selection_chain(&self, path: &str, lines: &[String], sel: Selection) -> Vec<Selection> {
        let Some(lsp) = self.vsx.language_services.active_lsp.clone() else {
            return Vec::new();
        };
        let start = sel.start();
        let Some(line) = lines.get(start.row) else {
            return Vec::new();
        };
        let col16 = char_to_utf16(strip(line), start.col);
        let to_pos = |p: &crate::editor::engine::lsp::LspPosition| {
            let text = lines.get(p.line).map_or("", |l| strip(l));
            Position::new(p.line, utf16_to_char(text, p.character))
        };
        lsp.request_selection_range(Path::new(path), start.row, col16, LSP_SELECTION_TIMEOUT)
            .iter()
            .map(|r| Selection::new(to_pos(&r.start), to_pos(&r.end)))
            .collect()
    }

    pub fn expand_selection(&mut self) -> bool {
        let Some(tab) = self
            .active_tab()
            .filter(|t| t.preview.is_none() && is_file_tab(t))
        else {
            return false;
        };
        let (path, lines, cur) = (
            tab.path.clone(),
            tab.lines.clone(),
            tab.model.cursors.primary,
        );
        let chain = self.lsp_selection_chain(&path, &lines, cur);
        let Some(next) = expand(&lines, cur, &chain) else {
            return false;
        };
        let Some(tab) = self.active_tab_mut() else {
            return false;
        };
        tab.expand.pushed(cur, next);
        tab.model.cursors.set_main_cursor(next.active);
        tab.model.cursors.primary = next;
        tab.sync_from_model();
        true
    }

    pub fn shrink_selection(&mut self) -> bool {
        let Some(tab) = self.active_tab_mut() else {
            return false;
        };
        let cur = tab.model.cursors.primary;
        let Some(prev) = tab.expand.shrink(cur) else {
            return false;
        };
        tab.model.cursors.primary = prev;
        tab.model.cursors.clear_secondary();
        tab.sync_from_model();
        true
    }

    // ── Closed tabs and tab order ───────────────────────────────────────────

    pub(super) fn remember_closed_tab(&mut self, idx: usize) {
        let Some(tab) = self.editor.tabs.get(idx).filter(|t| is_file_tab(t)) else {
            return;
        };
        self.editor.closed.push(ClosedTab {
            path: tab.path.clone(),
            row: tab.cursor_row,
            col: tab.cursor_col,
            index: idx,
            pinned: tab.is_pinned,
        });
    }

    /// Reopen the most recently closed tab whose file still exists.
    pub fn reopen_closed_tab(&mut self) -> bool {
        while let Some(c) = self.editor.closed.pop() {
            if !Path::new(&c.path).is_file() {
                continue;
            }
            if let Some(i) = self.editor.tabs.iter().position(|t| t.path == c.path) {
                self.select_tab(i);
                return true;
            }
            self.open_file(&c.path);
            let last = self.editor.tabs.len().saturating_sub(1);
            if self.editor.tabs.get(last).is_some_and(|t| t.path == c.path) {
                self.move_tab(last, c.index.min(last));
                if let Some(tab) = self.active_tab_mut() {
                    let row = c.row.min(tab.lines.len().saturating_sub(1));
                    tab.cursor_row = row;
                    tab.cursor_col = c.col;
                    tab.model.set_cursor(row, c.col);
                    tab.is_pinned = c.pinned;
                }
                return true;
            }
        }
        false
    }

    /// Move the tab at `from` to position `to`; the active tab stays active.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        let n = self.editor.tabs.len();
        if from >= n || to >= n || from == to {
            return false;
        }
        let tab = self.editor.tabs.remove(from);
        self.editor.tabs.insert(to, tab);
        self.editor.active_idx = self.editor.active_idx.map(|a| match a {
            a if a == from => to,
            a if from < a && a <= to => a - 1,
            a if to <= a && a < from => a + 1,
            a => a,
        });
        self.save_session();
        true
    }
}
