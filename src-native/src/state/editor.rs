// Editor Tab and Buffer State for Native GPUI powered by Monaco Engine.

use crate::editor::engine::tokenizer::{LexerState, Tokenizer};
use crate::editor::engine::MonacoModel;
use std::path::Path;

/// A tab showing something other than editable text.
#[derive(Clone)]
pub enum TabPreview {
    /// Decoded image, ready to blit, with its pixel size.
    Image(std::sync::Arc<gpui_kit::gpui::RenderImage>, u32, u32),
    /// Text recovered from a container the editor cannot edit (docx, xlsx,
    /// pptx). The tab holds the extracted text and must not write it back.
    Document { kind: String },
    /// Nothing to show in-process; `note` says why.
    Unviewable { note: String },
}

// Hand-written because `RenderImage` is a GPU handle with no Debug, and
// `OpenTab` derives Debug.
impl std::fmt::Debug for TabPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TabPreview::Image(_, w, h) => write!(f, "Image({w}x{h})"),
            TabPreview::Document { kind } => write!(f, "Document({kind})"),
            TabPreview::Unviewable { note } => write!(f, "Unviewable({note})"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct OpenTab {
    pub path: String,
    pub title: String,
    pub dirty: bool,
    pub is_pinned: bool,
    pub cursor_row: usize, // 0-indexed line
    pub cursor_col: usize, // 0-indexed char column
    pub scroll_row: usize,
    pub lines: Vec<String>,
    synced_revision: crate::editor::DocumentRevision,
    /// Content as last written to disk (baseline for gutter change decorations).
    pub saved_lines: Vec<String>,
    pub line_tokens: Vec<Vec<crate::editor::engine::tokenizer::TokenSpan>>,
    /// Lexer state ENTERING each line (parallel to `lines`/`line_tokens`).
    pub line_states: Vec<LexerState>,
    pub model: MonacoModel,
    pub markdown_reader_mode: bool,
    pub is_settings: bool,
    /// Set for non-text files; the editor area renders these instead of the
    /// text buffer, and saving is refused.
    pub preview: Option<TabPreview>,
    /// When the text last changed and the language server hasn't seen it yet.
    /// `AppState::sync_lsp_changes` debounces on this.
    pub lsp_dirty_at: Option<std::time::Instant>,
    /// Selections walked through by Expand Selection, so Shrink can undo them.
    pub expand: crate::editor::selection_expand::ExpandStack,
    /// The file changed on disk while this tab had unsaved edits.
    pub conflict: bool,
}

impl OpenTab {
    pub fn new_settings() -> Self {
        let mut tab = Self::new(
            "hades://settings".to_string(),
            "Settings".to_string(),
            String::new(),
        );
        tab.is_settings = true;
        tab
    }
    /// In-memory buffer with no file on disk yet; the extension is chosen at
    /// Save-As time. Path uses the `untitled://` scheme like `hades://settings`.
    pub fn new_untitled(name: &str) -> Self {
        let mut tab = Self::new(
            format!("untitled://{name}"),
            name.to_string(),
            String::new(),
        );
        tab.dirty = true;
        tab
    }

    /// True while this buffer has never been written to disk.
    pub fn is_untitled(&self) -> bool {
        self.path.starts_with("untitled://")
    }

    pub fn new(path: String, title: String, content: String) -> Self {
        let is_large_file = content.len() > 1_000_000;
        let language = crate::editor::engine::languages::language_for_path(Path::new(&path));
        let lang = if is_large_file {
            "plaintext"
        } else {
            &language
        };
        let mut model = MonacoModel::new(content, lang.to_string());
        let lines = model.buffer.lines().to_vec();
        let (line_tokens, line_states) = if is_large_file {
            (Vec::new(), Vec::new())
        } else {
            let mut tokens = Vec::with_capacity(lines.len());
            let mut states = Vec::with_capacity(lines.len());
            let mut state = LexerState::Normal;
            for l in &lines {
                states.push(state);
                let (spans, next) = Tokenizer::tokenize_line_with_state(l, lang, state);
                tokens.push(spans);
                state = next;
            }
            (tokens, states)
        };

        Self {
            path,
            title,
            dirty: false,
            is_pinned: false,
            cursor_row: 0,
            cursor_col: 0,
            scroll_row: 0,
            synced_revision: model.buffer.revision(),
            saved_lines: lines.clone(),
            lines,
            line_tokens,
            line_states,
            model,
            markdown_reader_mode: false,
            is_settings: false,
            preview: None,
            lsp_dirty_at: None,
            expand: Default::default(),
            conflict: false,
        }
    }

    pub fn language(&self) -> &str {
        &self.model.language
    }

    pub fn refresh_line_tokens(&mut self) {
        self.synced_revision = self.model.buffer.revision();
        self.lsp_dirty_at = Some(std::time::Instant::now());
        let mut tokens = Vec::with_capacity(self.lines.len());
        let mut states = Vec::with_capacity(self.lines.len());
        let mut state = LexerState::Normal;
        for l in &self.lines {
            states.push(state);
            let (spans, next) = Tokenizer::tokenize_line_with_state(l, &self.model.language, state);
            tokens.push(spans);
            state = next;
        }
        self.line_tokens = tokens;
        self.line_states = states;
    }

    /// Reload buffer content from a fresh string (e.g. workspace reload / disk change),
    /// keeping tab path, language, and cursor positions intact.
    pub fn reload_from_content(&mut self, content: String) {
        let is_large = content.len() > 1_000_000;
        self.model.buffer = crate::editor::PieceTable::new(content);
        self.lines = self.model.buffer.lines().to_vec();
        self.synced_revision = self.model.buffer.revision();
        self.saved_lines = self.lines.clone();
        self.dirty = false;
        if !is_large && self.model.language != "plaintext" {
            self.model
                .folding
                .compute_from_lines(self.model.buffer.lines());
            self.model.wrap.recompute(self.model.buffer.lines());
        }
        if is_large {
            self.line_tokens.clear();
            self.line_states.clear();
            self.lsp_dirty_at = Some(std::time::Instant::now());
        } else {
            self.refresh_line_tokens();
        }
    }

    /// Re-tokenize changed rows, then continue until the lexer state stabilizes.
    fn resync_tokens(&mut self, start_row: usize, last_changed: usize) {
        let lang = self.model.language.clone();
        let mut state = self
            .line_states
            .get(start_row)
            .copied()
            .unwrap_or(LexerState::Normal);
        for r in start_row..self.lines.len() {
            self.line_states[r] = state;
            let (spans, next) = Tokenizer::tokenize_line_with_state(&self.lines[r], &lang, state);
            self.line_tokens[r] = spans;
            state = next;
            if let Some(&cached) = self.line_states.get(r + 1) {
                if r >= last_changed && cached == state {
                    break;
                }
            }
        }
    }

    pub fn accept_completion(&mut self, index: usize) -> bool {
        if !self.model.accept_completion(index) {
            return false;
        }
        self.sync_from_model();
        self.dirty = true;
        true
    }

    /// Sync cursor/scroll/lines from the model and incrementally refresh
    /// tokenization around the edit (stateful, multi-line aware).
    pub fn sync_from_model(&mut self) {
        self.cursor_row = self.model.cursor_row();
        self.cursor_col = self.model.cursor_col();
        self.scroll_row = self.model.scroll_row;
        let revision = self.model.buffer.revision();
        if self.synced_revision == revision {
            return;
        }
        let edit = self.model.buffer.line_edit_since(self.synced_revision).filter(|edit| {
            edit.old_rows.end <= self.lines.len()
                && self.lines.len() - edit.old_rows.len() + edit.new_rows.len() == self.model.buffer.line_count()
                && (self.line_tokens.is_empty()
                    || (self.line_states.len() == self.lines.len() && self.line_tokens.len() == self.lines.len()))
        }).cloned();
        self.synced_revision = revision;
        if let Some(edit) = edit {
            let replacement = self.model.buffer.lines()[edit.new_rows.clone()].to_vec();
            self.lines.splice(edit.old_rows.clone(), replacement);
            self.lsp_dirty_at = Some(std::time::Instant::now());
            if !self.line_tokens.is_empty() {
                let first = edit.new_rows.start;
                let incoming = self.line_states[first];
                self.line_states.splice(
                    edit.old_rows.clone(),
                    std::iter::repeat_n(incoming, edit.new_rows.len()),
                );
                self.line_tokens.splice(
                    edit.old_rows,
                    std::iter::repeat_with(Vec::new).take(edit.new_rows.len()),
                );
                self.resync_tokens(first, edit.new_rows.end - 1);
            }
            return;
        }
        let new_lines = self.model.buffer.lines();

        // Large files leave tokens and states empty for on-demand highlighting.
        if self.line_tokens.is_empty() {
            new_lines.clone_into(&mut self.lines);
            self.lsp_dirty_at = Some(std::time::Instant::now());
            return;
        }

        if new_lines.len() != self.lines.len()
            || self.line_states.len() != self.lines.len()
            || self.line_tokens.len() != self.lines.len()
        {
            new_lines.clone_into(&mut self.lines);
            self.refresh_line_tokens();
            return;
        }

        let mut changed_rows = None;
        for (row, (old, new)) in self.lines.iter_mut().zip(new_lines).enumerate() {
            if old != new {
                old.clone_from(new);
                let (first, _) = changed_rows.unwrap_or((row, row));
                changed_rows = Some((first, row));
            }
        }
        if let Some((first, last)) = changed_rows {
            self.lsp_dirty_at = Some(std::time::Instant::now());
            self.resync_tokens(first, last);
        }
    }

    pub fn content(&self) -> String {
        self.lines.join("\n")
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn current_line(&self) -> &str {
        self.lines
            .get(self.cursor_row)
            .map(|s| s.as_str())
            .unwrap_or("")
    }

    pub fn insert_char(&mut self, c: char) {
        self.model.insert_char(c);
        self.dirty = true;
        self.sync_from_model();
    }

    pub fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.model.insert_text(text);
        self.dirty = true;
        self.sync_from_model();
    }

    pub(crate) fn paste_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.model.paste_text(&text.replace("\r\n", "\n").replace('\r', "\n"));
        self.sync_from_model();
        self.dirty = self.lines != self.saved_lines;
    }

    pub fn insert_newline(&mut self) {
        self.model.insert_newline();
        self.dirty = true;
        self.sync_from_model();
    }

    pub fn backspace(&mut self) {
        self.model.backspace();
        self.dirty = true;
        self.sync_from_model();
    }

    pub fn delete(&mut self) {
        self.model.delete();
        self.dirty = true;
        self.sync_from_model();
    }

    pub fn move_left(&mut self) {
        self.model.move_left(false);
        self.sync_from_model();
    }

    pub fn move_right(&mut self) {
        self.model.move_right(false);
        self.sync_from_model();
    }

    pub fn move_up(&mut self) {
        self.model.move_up(false);
        self.sync_from_model();
    }

    pub fn move_down(&mut self) {
        self.model.move_down(false);
        self.sync_from_model();
    }

    pub fn undo(&mut self) -> bool {
        let res = self.model.undo();
        if res {
            self.sync_from_model();
            self.dirty = self.lines != self.saved_lines;
        }
        res
    }

    pub fn redo(&mut self) -> bool {
        let res = self.model.redo();
        if res {
            self.sync_from_model();
            self.dirty = self.lines != self.saved_lines;
        }
        res
    }

    pub fn toggle_comment(&mut self) {
        let sel = self.model.cursors.primary;
        if let Some(edit) =
            crate::editor::comment::toggle_comment(&self.lines, sel, &self.model.language)
        {
            crate::editor::line_edit::apply(&mut self.model, &edit);
            self.dirty = true;
            self.sync_from_model();
        }
    }

    pub fn add_cursor_above(&mut self) {
        self.model.add_cursor_above();
        self.sync_from_model();
    }

    pub fn add_cursor_below(&mut self) {
        self.model.add_cursor_below();
        self.sync_from_model();
    }

    pub fn add_next_occurrence(&mut self) -> bool {
        let res = crate::editor::engine::multi_cursor::add_next_occurrence(&mut self.model);
        self.sync_from_model();
        res
    }

    pub fn select_all_occurrences(&mut self) -> usize {
        let count = crate::editor::engine::multi_cursor::select_all_occurrences(&mut self.model);
        self.sync_from_model();
        count
    }

    pub fn cursor_undo(&mut self) -> bool {
        let res = crate::editor::engine::multi_cursor::cursor_undo(&mut self.model);
        self.sync_from_model();
        res
    }

    pub fn clear_secondary_cursors(&mut self) {
        self.model.cursors.clear_secondary();
        self.sync_from_model();
    }

    pub fn select_all(&mut self) {
        self.model.select_all();
        self.sync_from_model();
    }

    /// Text covered by the current selection(s), or `None` when nothing is selected.
    pub fn selected_text(&self) -> Option<String> {
        let mut sels = self.model.cursors.all_selections();
        sels.sort_by_key(|s| s.start());
        let mut out = String::new();
        let mut any = false;
        for sel in sels {
            if sel.is_empty() {
                continue;
            }
            any = true;
            if !out.is_empty() {
                out.push('\n');
            }
            let (start, end) = (sel.start(), sel.end());
            for row in start.row..=end.row {
                let Some(line) = self.lines.get(row) else {
                    break;
                };
                let from = if row == start.row { start.col } else { 0 };
                let to = if row == end.row {
                    end.col
                } else {
                    line.chars().count()
                };
                let chars: Vec<char> = line.chars().collect();
                let from = from.min(chars.len());
                let to = to.min(chars.len());
                if to > from {
                    out.extend(chars[from..to].iter());
                }
                if row < end.row {
                    out.push('\n');
                }
            }
        }
        if any {
            Some(out)
        } else {
            None
        }
    }

    /// Delete the current selection(s). Returns the removed text when a cut happened.
    pub fn cut_selection(&mut self) -> Option<String> {
        let removed = self.model.delete_selection()?;
        self.dirty = true;
        self.sync_from_model();
        Some(removed)
    }

    pub fn scroll_by(&mut self, delta: i32) {
        self.model.scroll_by(delta);
        self.scroll_row = self.model.scroll_row;
    }

    pub fn scroll_to(&mut self, row: usize) {
        self.model.scroll_to(row);
        self.scroll_row = self.model.scroll_row;
    }

    pub fn ensure_cursor_visible(&mut self, visible_lines: usize) {
        self.model.ensure_cursor_visible(visible_lines);
        self.scroll_row = self.model.scroll_row;
    }

    pub(crate) fn apply_formatting(&mut self, edits: &[crate::editor::LspTextEdit]) -> bool {
        if edits.is_empty() {
            return false;
        }
        self.model.apply_text_edits(edits);
        self.sync_from_model();
        self.dirty = true;
        true
    }
}
