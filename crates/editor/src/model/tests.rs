use super::MonacoModel;

#[test]
fn unicode_paste_is_separate_from_neighboring_typing() {
    let mut model = MonacoModel::new(String::new(), "plaintext".into());
    model.insert_char('a');
    model.paste_text("猫");
    model.insert_char('b');
    model.insert_char('c');
    assert_eq!(model.content(), "a猫bc");

    assert!(model.undo());
    assert_eq!(model.content(), "a猫");
    assert!(model.undo());
    assert_eq!(model.content(), "a");
    assert!(model.redo());
    assert_eq!(model.content(), "a猫");
    assert!(model.redo());
    assert_eq!(model.content(), "a猫bc");
}

#[test]
fn completion_expands_snippet_and_keeps_tab_stops_after_edit() {
    use crate::completion::{CompletionItem, CompletionKind};

    let mut model = MonacoModel::new("wid".into(), "dart".into());
    model.set_cursor(0, 3);
    model.completions.open(
        vec![CompletionItem {
            label: "widget".into(),
            kind: CompletionKind::Snippet,
            detail: String::new(),
            insert_text: "Widget(${1:name}, ${2:child})$0".into(),
            replace_start: None,
            docs: String::new(),
            source: "Snippets".into(),
        }],
        "wid".into(),
        (0, 3),
    );
    assert!(model.accept_completion(0));
    assert_eq!(model.buffer.text(), "Widget(name, child)");
    assert!(!model.cursors.primary.is_empty());
    model.insert_text("漢字");
    assert!(model.step_snippet_tab_stop(false));
    assert_eq!(model.cursors.primary.start().col, 11);
    assert_eq!(model.cursors.primary.end().col, 16);
    assert!(model.step_snippet_tab_stop(false));
    assert_eq!(model.cursor_col(), 17);
    assert!(model.snippet_session.is_none());
    assert!(model.undo());
    assert!(model.undo());
    assert_eq!(model.buffer.text(), "wid");
}

#[test]
fn test_monaco_model_full_lifecycle() {
    let mut model = MonacoModel::new("fn main() {\n\n}\n".into(), "rust".into());
    assert_eq!(model.line_count(), 4);
    assert_eq!(model.cursor_row(), 0);

    // Move into function body
    model.set_cursor(1, 0);
    model.insert_text("    let x = 42;");
    assert_eq!(model.line(1), "    let x = 42;");

    // Undo
    assert!(model.undo());
    assert_eq!(model.line(1), "");

    // Redo
    assert!(model.redo());
    assert_eq!(model.line(1), "    let x = 42;");
}

#[test]
fn test_monaco_model_multicursor() {
    let mut model = MonacoModel::new("a\nb\nc\n".into(), "rust".into());
    model.set_cursor(0, 1);
    model.add_cursor_below(); // adds cursor at row 1, col 1
    assert_eq!(model.cursors.all_cursors().len(), 2);

    model.insert_text("1");
    assert_eq!(model.line(0), "a1");
    assert_eq!(model.line(1), "b1");
}

#[test]
fn test_monaco_model_snippet_expansion() {
    let mut model = MonacoModel::new("".into(), "rust".into());
    model.insert_snippet("fn ${1:foo}() -> ${2:bool} { $0 }");

    assert_eq!(model.content(), "fn foo() -> bool {  }");
    assert!(model.snippet_session.is_some());

    // Step to $2
    assert!(model.step_snippet_tab_stop(false));
    // Step to $0 (exits session)
    assert!(model.step_snippet_tab_stop(false));
    assert!(model.snippet_session.is_none());
}

#[test]
fn test_monaco_model_apply_text_edits() {
    use crate::lsp::{LspPosition, LspRange, LspTextEdit};

    let mut model = MonacoModel::new("let mut a = 1;\nlet mut b = 2;\n".into(), "rust".into());
    let edits = vec![
        LspTextEdit {
            range: LspRange {
                start: LspPosition {
                    line: 0,
                    character: 8,
                },
                end: LspPosition {
                    line: 0,
                    character: 9,
                },
            },
            new_text: "foo".to_string(),
        },
        LspTextEdit {
            range: LspRange {
                start: LspPosition {
                    line: 1,
                    character: 8,
                },
                end: LspPosition {
                    line: 1,
                    character: 9,
                },
            },
            new_text: "bar".to_string(),
        },
    ];

    model.apply_text_edits(&edits);
    assert_eq!(model.line(0), "let mut foo = 1;");
    assert_eq!(model.line(1), "let mut bar = 2;");

    // Undo edits
    assert!(model.undo());
    assert_eq!(model.line(0), "let mut a = 1;");
    assert_eq!(model.line(1), "let mut b = 2;");

    // Redo edits
    assert!(model.redo());
    assert_eq!(model.line(0), "let mut foo = 1;");
    assert_eq!(model.line(1), "let mut bar = 2;");
}
