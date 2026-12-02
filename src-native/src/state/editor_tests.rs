use super::editor::OpenTab;
use crate::editor::engine::tokenizer::LexerState;
use crate::editor::engine::tokenizer::TokenType;

#[test]
fn markdown_tabs_open_in_editable_source_mode() {
    let mut tab = OpenTab::new("README.md".into(), "README.md".into(), "# Readme".into());
    assert_eq!(tab.language(), "markdown");
    assert!(!tab.markdown_reader_mode);
    tab.model.set_cursor(0, 8);
    tab.insert_text(" title");
    assert_eq!(tab.content(), "# Readme title");
}

#[test]
fn splitting_a_line_keeps_unaffected_rows_and_refreshes_lexer_state() {
    let mut tab = OpenTab::new("a.rs".into(), "a.rs".into(), "let n = 1;\nlet untouched = 2;\n".into());
    let suffix = tab.lines[1].as_ptr();
    tab.model.set_cursor(0, 0);
    tab.insert_text("/*\n");
    assert_eq!(tab.lines[2].as_ptr(), suffix);
    assert_eq!(tab.line_tokens[2][0].token_type, TokenType::Comment);
    assert!(tab.undo());
    assert_eq!(tab.lines[1].as_ptr(), suffix);
    assert_eq!(tab.line_states[1], LexerState::Normal);
}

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

#[test]
fn cursor_navigation_keeps_the_existing_text_snapshot() {
    let mut tab = OpenTab::new("test.rs".into(), "test.rs".into(), "first\nsecond".into());
    let allocation = tab.lines.as_ptr();
    let line_allocation = tab.lines[0].as_ptr();

    tab.move_down();
    tab.move_right();

    assert_eq!((tab.cursor_row, tab.cursor_col), (1, 1));
    assert_eq!(tab.lines.as_ptr(), allocation);
    assert_eq!(tab.lines[0].as_ptr(), line_allocation);
    assert!(tab.lsp_dirty_at.is_none());
}

#[test]
fn formatting_retokenizes_disjoint_edits_in_the_same_document() {
    use crate::editor::{LspPosition, LspRange, LspTextEdit};

    let mut tab = OpenTab::new(
        "test.rs".into(),
        "test.rs".into(),
        "foo\nuntouched\nbar".into(),
    );
    let edits = [0, 2].map(|line| LspTextEdit {
        range: LspRange {
            start: LspPosition { line, character: 0 },
            end: LspPosition { line, character: 3 },
        },
        new_text: "let".into(),
    });

    assert!(tab.apply_formatting(&edits));
    assert_eq!(tab.content(), "let\nuntouched\nlet");
    assert_eq!(tab.line_tokens[0][0].token_type, TokenType::Keyword);
    assert_eq!(tab.line_tokens[2][0].token_type, TokenType::Keyword);
    assert!(tab.dirty);
    assert!(tab.lsp_dirty_at.is_some());
}
