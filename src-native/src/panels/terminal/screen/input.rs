use super::paint::CellPoint;
use super::*;
use crate::terminal_pty::NativePtySession;
use ::engine::domain::terminal::vt::search::{SearchMatch, SearchPattern};

#[derive(Default)]
pub(super) struct TerminalSearch {
    query: String,
    pattern: Option<SearchPattern>,
    last: Option<SearchResult>,
}

struct SearchResult {
    revision: u64,
    after: Option<CellPoint>,
    found: Option<SearchMatch>,
}

impl TerminalSearch {
    fn edit(&mut self, update: impl FnOnce(&mut String)) {
        update(&mut self.query);
        self.pattern = None;
        self.last = None;
    }

    fn find_next(
        &mut self,
        pty: &NativePtySession,
        after: Option<CellPoint>,
    ) -> Option<SearchMatch> {
        if self.query.is_empty() {
            return None;
        }
        let pattern = self
            .pattern
            .get_or_insert_with(|| SearchPattern::new(&self.query));
        let terminal = pty.grid.lock().ok()?;
        // Sample the revision with the grid locked so they describe the same
        // snapshot, even when the PTY reader is producing output.
        let revision = pty.revision();
        if let Some(last) = self
            .last
            .as_ref()
            .filter(|last| last.revision == revision && last.after == after)
        {
            return last.found;
        }
        let found = pattern.find_next(&terminal, after.map(|CellPoint(row, col)| (row, col)));
        self.last = Some(SearchResult {
            revision,
            after,
            found,
        });
        found
    }
}

impl TerminalScreenView {
    pub(super) fn search_row(&self) -> Option<AnyElement> {
        let query = &self.search.as_ref()?.query;
        Some(
            div()
                .px_2()
                .py_1()
                .text_xs()
                .bg(self.colors.search_background())
                .text_color(self.colors.search_foreground())
                .child(format!("Find  {query}│    Enter Next    Esc Close"))
                .into_any_element(),
        )
    }

    pub(crate) fn handle_key(
        &mut self,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> Result<bool, String> {
        let key = &event.keystroke.key;
        let modifiers = event.keystroke.modifiers;
        let key_name = key.to_ascii_lowercase();
        let shortcut =
            !modifiers.alt && (modifiers.control || modifiers.platform) && modifiers.shift;
        let system_clipboard = modifiers.platform && !modifiers.alt && !modifiers.shift;
        match key_name.as_str() {
            "f" if shortcut => self.search = Some(TerminalSearch::default()),
            "c" if shortcut || system_clipboard => {
                if let Some(text) = self.copy_selection() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            "v" if shortcut
                || system_clipboard
                || (!cfg!(target_os = "macos")
                    && modifiers.control
                    && !modifiers.alt
                    && !modifiers.shift) =>
            {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    if let Some(search) = &mut self.search {
                        search
                            .edit(|query| query.extend(text.chars().filter(|ch| !ch.is_control())));
                    } else if let Some(pty) = &self.pty {
                        pty.write_input(&text)?;
                        self.follow_live_input(cx);
                    }
                }
            }
            _ if shortcut && self.search.is_none() => return Ok(false),
            _ => return Ok(self.handle_search_text(event, cx)),
        }
        cx.notify();
        Ok(true)
    }

    pub(crate) fn follow_live_input(&mut self, cx: &mut Context<Self>) {
        if self.scroll.rows() != 0 || self.selection.is_some() {
            self.scroll.set_rows(0);
            self.selection = None;
            cx.notify();
        }
    }

    fn handle_search_text(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let key = &event.keystroke.key;
        let Some(search) = &mut self.search else {
            return false;
        };
        match key.as_str() {
            "escape" => self.search = None,
            "enter" => self.find_next(),
            "backspace" => {
                search.edit(|query| {
                    query.pop();
                });
            }
            _ => {
                if let Some(value) = event
                    .keystroke
                    .key_char
                    .as_deref()
                    .filter(|v| !v.chars().any(char::is_control))
                    .or_else(|| (key == "space").then_some(" "))
                {
                    search.edit(|query| query.push_str(value));
                }
            }
        }
        cx.notify();
        true
    }

    fn copy_selection(&self) -> Option<String> {
        let (a, b) = self.selection.filter(|(a, b)| a != b)?;
        let (start, end) = (a.min(b), a.max(b));
        let terminal = self.pty.as_ref()?.grid.lock().ok()?;
        let mut output = String::new();
        for row in start.0..=end.0 {
            let Some(cells) = terminal.buffer_row(row) else {
                break;
            };
            let left = if row == start.0 { start.1 } else { 0 };
            let right = if row == end.0 { end.1 } else { cells.len() };
            if row != start.0 {
                output.push('\n');
            }
            let selected = cells
                .get(left.min(cells.len())..right.min(cells.len()))
                .unwrap_or_default();
            let text: String = selected
                .iter()
                .filter(|cell| !cell.is_wide_continuation())
                .map(|cell| cell.ch)
                .collect();
            output.push_str(if row == end.0 { &text } else { text.trim_end() });
        }
        Some(output)
    }

    fn find_next(&mut self) {
        let (Some(search), Some(pty)) = (&mut self.search, &self.pty) else {
            return;
        };
        let after = self.selection.map(|(_, end)| end);
        if let Some(hit) = search.find_next(pty, after) {
            self.scroll
                .set_rows(hit.history_rows.saturating_sub(hit.row));
            self.selection = Some((
                CellPoint(hit.row, hit.start_column),
                CellPoint(hit.row, hit.end_column),
            ));
        }
    }
}
