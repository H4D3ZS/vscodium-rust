// Editor Tab and Buffer State for Native GPUI powered by Monaco Engine.

use crate::editor::engine::tokenizer::{LexerState, Tokenizer};
use crate::editor::engine::MonacoModel;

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

    pub fn new(path: String, title: String, content: String) -> Self {
        let lower = path.to_lowercase();
        let is_large_file = content.len() > 1_000_000;
        let is_markdown = lower.ends_with(".md") || lower.ends_with(".markdown");
        let lang = if is_large_file {
            "plaintext"
        } else if lower.ends_with(".rs") {
            "rust"
        } else if lower.ends_with(".ts") || lower.ends_with(".tsx") {
            "typescript"
        } else if lower.ends_with(".js") || lower.ends_with(".jsx") {
            "javascript"
        } else if lower.ends_with(".py") {
            "python"
        } else if lower.ends_with(".json") {
            "json"
        } else if lower.ends_with(".toml") {
            "toml"
        } else if is_markdown {
            "markdown"
        } else if lower.ends_with(".html") || lower.ends_with(".htm") {
            "html"
        } else if lower.ends_with(".css") || lower.ends_with(".scss") {
            "css"
        } else if lower.ends_with(".sh") || lower.ends_with(".bash") {
            "bash"
        } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
            "yaml"
        } else if lower.ends_with(".sql") {
            "sql"
        } else {
            "plaintext"
        };

        let mut model = MonacoModel::new(content.clone(), lang.to_string());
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
            saved_lines: lines.clone(),
            lines,
            line_tokens,
            line_states,
            model,
            markdown_reader_mode: is_markdown,
            is_settings: false,
            preview: None,
            lsp_dirty_at: None,
        }
    }

    pub fn language(&self) -> &str {
        &self.model.language
    }

    pub fn refresh_line_tokens(&mut self) {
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
        let is_plain_or_huge = self.model.language == "plaintext" || content.len() > 1_000_000;
        self.model.buffer = crate::editor::PieceTable::new(content);
        self.lines = self.model.buffer.lines().to_vec();
        self.saved_lines = self.lines.clone();
        self.dirty = false;
        if !is_plain_or_huge {
            self.model.folding.compute_from_lines(self.model.buffer.lines());
            self.model.wrap.recompute(self.model.buffer.lines());
            self.refresh_line_tokens();
        }
    }

    /// Re-tokenize from `start_row` forward, stopping at the first row whose
    /// recomputed entering state matches the cached one (stable point).
    fn resync_tokens_from(&mut self, start_row: usize) {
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
                if cached == state {
                    break;
                }
            }
        }
    }

    /// Sync cursor/scroll/lines from the model and incrementally refresh
    /// tokenization around the edit (stateful, multi-line aware).
    pub fn sync_from_model(&mut self) {
        self.cursor_row = self.model.cursor_row();
        self.cursor_col = self.model.cursor_col();
        self.scroll_row = self.model.scroll_row;
        let new_lines = self.model.buffer.lines().to_vec();

        // Large files: tokens/states stay empty; view falls back to per-line.
        if self.line_tokens.is_empty() && !new_lines.is_empty() {
            self.lines = new_lines;
            return;
        }

        if new_lines.len() != self.lines.len()
            || self.line_states.len() != self.lines.len()
            || self.line_tokens.len() != self.lines.len()
        {
            self.lines = new_lines;
            self.refresh_line_tokens(); // also marks the LSP copy stale
            return;
        }

        // Find the first row whose text changed.
        let mut start_row = self.lines.len();
        for (i, (old, new)) in self.lines.iter().zip(new_lines.iter()).enumerate() {
            if old != new {
                start_row = i;
                break;
            }
        }

        self.lines = new_lines;
        if start_row < self.lines.len() {
            self.lsp_dirty_at = Some(std::time::Instant::now());
            self.resync_tokens_from(start_row);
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
        }
        res
    }

    pub fn redo(&mut self) -> bool {
        let res = self.model.redo();
        if res {
            self.sync_from_model();
        }
        res
    }

    pub fn toggle_comment(&mut self) {
        self.model.toggle_comment();
        self.dirty = true;
        self.sync_from_model();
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

    pub fn save_to_disk(&mut self) -> std::io::Result<()> {
        let content = self.model.content();
        std::fs::write(&self.path, &content)?;
        self.dirty = false;
        self.saved_lines = self.model.buffer.lines().to_vec();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{LexerState, OpenTab};
    use crate::editor::engine::tokenizer::TokenType;

    #[test]
    fn test_opentab_insert_char_and_backspace() {
        let mut tab = OpenTab::new("test.rs".into(), "test.rs".into(), "".into());
        assert_eq!(tab.content(), "");
        tab.insert_char('f');
        tab.insert_char('n');
        tab.insert_char(' ');
        assert_eq!(tab.content(), "fn ");
        assert_eq!(tab.cursor_col, 3);
        assert!(tab.dirty);

        tab.backspace();
        assert_eq!(tab.content(), "fn");
        assert_eq!(tab.cursor_col, 2);
    }

    #[test]
    fn test_opentab_newline_and_multiline_navigation() {
        let mut tab = OpenTab::new("test.rs".into(), "test.rs".into(), "line1\nline2".into());
        assert_eq!(tab.lines.len(), 2);
        assert_eq!(tab.cursor_row, 0);

        tab.move_down();
        assert_eq!(tab.cursor_row, 1);

        tab.insert_newline();
        assert_eq!(tab.lines.len(), 3);
        assert_eq!(tab.cursor_row, 2);
        assert_eq!(tab.cursor_col, 0);

        tab.move_up();
        assert_eq!(tab.cursor_row, 1);
    }

    #[test]
    fn test_opentab_delete() {
        let mut tab = OpenTab::new("test.rs".into(), "test.rs".into(), "ab".into());
        tab.cursor_col = 0;
        tab.model.set_cursor(0, 0);
        tab.delete();
        assert_eq!(tab.content(), "b");
    }

    #[test]
    fn test_opentab_selected_text_none_without_selection() {
        let mut tab = OpenTab::new("sel.rs".into(), "sel.rs".into(), "hello world".into());
        tab.model.set_cursor(0, 3);
        assert!(tab.selected_text().is_none());
        assert!(tab.cut_selection().is_none());
    }

    #[test]
    fn test_opentab_selected_text_single_line() {
        let mut tab = OpenTab::new("sel.rs".into(), "sel.rs".into(), "hello world".into());
        tab.model.move_right(true);
        tab.model.move_right(true);
        tab.model.move_right(true);
        tab.model.move_right(true);
        tab.model.move_right(true);
        assert_eq!(tab.selected_text().as_deref(), Some("hello"));
    }

    #[test]
    fn test_opentab_selected_text_multiline() {
        let mut tab = OpenTab::new("sel.rs".into(), "sel.rs".into(), "abc\ndef".into());
        tab.model.set_cursor(0, 1);
        tab.model.move_down(true);
        tab.model.move_right(true);
        assert_eq!(tab.selected_text().as_deref(), Some("bc\nde"));
    }

    #[test]
    fn test_opentab_select_all_then_cut_removes_everything() {
        let mut tab = OpenTab::new("sel.rs".into(), "sel.rs".into(), "abc\ndef".into());
        tab.select_all();
        assert_eq!(tab.selected_text().as_deref(), Some("abc\ndef"));
        assert_eq!(tab.cut_selection().as_deref(), Some("abc\ndef"));
        assert_eq!(tab.content(), "");
        assert!(tab.dirty);
        assert!(tab.selected_text().is_none());
    }

    #[test]
    fn test_opentab_cut_is_undoable() {
        let mut tab = OpenTab::new("undo.rs".into(), "undo.rs".into(), "abc\ndef".into());
        tab.model.set_cursor(0, 1);
        tab.model.move_right(true);
        tab.model.move_right(true);
        assert_eq!(tab.cut_selection().as_deref(), Some("bc"));
        assert_eq!(tab.content(), "a\ndef");
        assert!(tab.undo());
        assert_eq!(tab.content(), "abc\ndef");
    }

    #[test]
    fn test_opentab_cut_without_selection_changes_nothing() {
        let mut tab = OpenTab::new("noop.rs".into(), "noop.rs".into(), "abc".into());
        assert!(tab.cut_selection().is_none());
        assert_eq!(tab.content(), "abc");
        assert!(!tab.dirty);
    }

    #[test]
    fn test_opentab_scrolling() {
        let text = (0..100)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut tab = OpenTab::new("scroll.rs".into(), "scroll.rs".into(), text);
        assert_eq!(tab.scroll_row, 0);

        tab.scroll_by(25);
        assert_eq!(tab.scroll_row, 25);

        tab.scroll_by(-10);
        assert_eq!(tab.scroll_row, 15);

        tab.scroll_by(-50);
        assert_eq!(tab.scroll_row, 0);

        tab.scroll_to(80);
        assert_eq!(tab.scroll_row, 80);

        tab.cursor_row = 10;
        tab.model.set_cursor(10, 0);
        tab.ensure_cursor_visible(30);
        assert_eq!(tab.scroll_row, 10);
    }

    #[test]
    fn test_opentab_undo_redo() {
        let mut tab = OpenTab::new("test.rs".into(), "test.rs".into(), "".into());
        tab.insert_char('x');
        assert_eq!(tab.content(), "x");
        assert!(tab.undo());
        assert_eq!(tab.content(), "");
        assert!(tab.redo());
        assert_eq!(tab.content(), "x");
    }

    #[test]
    fn test_undo_restores_backspaced_text() {
        let mut tab = OpenTab::new("test.rs".into(), "test.rs".into(), "".into());
        tab.insert_char('a');
        tab.insert_char('b');
        assert_eq!(tab.content(), "ab");

        // One undo restores both typed chars (typing coalescing).
        assert!(tab.undo());
        assert_eq!(tab.content(), "");

        assert!(tab.redo());
        assert_eq!(tab.content(), "ab");

        // Backspace deletes must be undoable.
        tab.backspace();
        assert_eq!(tab.content(), "a");
        assert!(tab.undo());
        assert_eq!(tab.content(), "ab");
    }

    #[test]
    fn test_delete_key_undoable() {
        let mut tab = OpenTab::new("test.rs".into(), "test.rs".into(), "ab".into());
        tab.model.set_cursor(0, 0);
        tab.delete();
        assert_eq!(tab.content(), "b");
        assert!(tab.undo());
        assert_eq!(tab.content(), "ab");
    }

    #[test]
    fn test_saved_baseline_tracks_changes() {
        let mut tab = OpenTab::new("test.rs".into(), "test.rs".into(), "abc".into());
        assert_eq!(tab.saved_lines, tab.lines);
        tab.insert_char('d');
        assert_ne!(tab.saved_lines, tab.lines);
        assert_eq!(tab.saved_lines[0], "abc");
        assert!(tab.undo());
        assert_eq!(tab.saved_lines, tab.lines);
    }

    #[test]
    fn test_multiline_block_comment_state_sync() {
        let mut tab = OpenTab::new(
            "test.rs".into(),
            "test.rs".into(),
            "/* first\nsecond */\nlet x = 1;".into(),
        );
        assert_eq!(tab.line_states.len(), 3);
        assert_eq!(tab.line_states[0], LexerState::Normal);
        assert_eq!(tab.line_states[1], LexerState::BlockComment);
        assert_eq!(tab.line_states[2], LexerState::Normal);
        assert_eq!(tab.line_tokens[1][0].token_type, TokenType::Comment);

        // Edit inside the comment region; state machine must stay consistent.
        tab.model.set_cursor(1, 3);
        tab.insert_char('x');
        assert_eq!(tab.lines[1], "secxond */");
        assert_eq!(tab.line_states[0], LexerState::Normal);
        assert_eq!(tab.line_states[1], LexerState::BlockComment);
        assert_eq!(tab.line_states[2], LexerState::Normal);
        assert_eq!(tab.line_tokens[1][0].token_type, TokenType::Comment);
    }

    #[test]
    fn test_rust_raw_string_state_sync() {
        let mut tab = OpenTab::new(
            "test.rs".into(),
            "test.rs".into(),
            "let s = r#\"line1\nline2\"#;\nfn main() {}".into(),
        );
        assert_eq!(tab.line_states[0], LexerState::Normal);
        assert_eq!(tab.line_states[1], LexerState::RawString(1));
        assert_eq!(tab.line_states[2], LexerState::Normal);
        assert_eq!(tab.line_tokens[1][0].token_type, TokenType::String);

        tab.model.set_cursor(1, 2);
        tab.insert_char('Z');
        assert_eq!(tab.line_states[1], LexerState::RawString(1));
        assert_eq!(tab.line_states[2], LexerState::Normal);
    }

    #[test]
    fn test_resync_stable_point_second_region_untouched() {
        let content = "/* a\nend */\nlet x = 1;\n/* b\nend */\nlet y = 2;";
        let mut tab = OpenTab::new("test.rs".into(), "test.rs".into(), content.into());
        let tokens_before = tab.line_tokens[5].clone();
        let states_before = tab.line_states.clone();

        tab.model.set_cursor(0, 4);
        tab.insert_char('Z');

        assert_eq!(tab.line_states[0], LexerState::Normal);
        assert_eq!(tab.line_states[1], LexerState::BlockComment);
        assert_eq!(tab.line_states[2], LexerState::Normal);
        assert_eq!(tab.line_tokens[5], tokens_before);
        assert_eq!(tab.line_states, states_before);
    }
}
