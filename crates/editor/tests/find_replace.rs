use editor::{FindDirection, FindOptions, FindPattern, MonacoModel, Position, Selection};

const AT_OR_AFTER: FindDirection = FindDirection::Next {
    include_current: true,
};
const AFTER: FindDirection = FindDirection::Next {
    include_current: false,
};

fn regex(query: &str) -> FindPattern {
    FindPattern::new(
        query,
        &FindOptions {
            is_regex: true,
            ..FindOptions::default()
        },
    )
    .unwrap()
}

fn selection(row: usize, start: usize, end: usize) -> Selection {
    Selection::new(Position::new(row, start), Position::new(row, end))
}

#[test]
fn finds_adjacent_unicode_matches_and_wraps_in_both_directions() {
    let lines = ["🦀égo🧪go🧪".into(), "skip".into(), "go🧪".into()];
    let pattern = FindPattern::new("go🧪", &FindOptions::default()).unwrap();
    let first = selection(0, 2, 5);
    let second = selection(0, 5, 8);
    let last = selection(2, 0, 3);

    assert_eq!(pattern.count(&lines), 3);
    assert_eq!(
        pattern.locate(&lines, first.start(), AT_OR_AFTER),
        Some(first)
    );
    assert_eq!(pattern.locate(&lines, first.start(), AFTER), Some(second));
    assert_eq!(
        pattern.locate(&lines, first.end(), AT_OR_AFTER),
        Some(second)
    );
    assert_eq!(pattern.locate(&lines, second.start(), AFTER), Some(last));
    assert_eq!(pattern.locate(&lines, last.start(), AFTER), Some(first));
    assert_eq!(
        pattern.locate(&lines, first.start(), FindDirection::Previous),
        Some(last),
    );
    assert_eq!(
        pattern.locate(&lines, last.start(), FindDirection::Previous),
        Some(second),
    );
}

#[test]
fn expands_captures_in_the_original_word_context() {
    let mut model = MonacoModel::new("🦀 preread read".into(), "plaintext".into());
    let pattern = regex(r"\B(read)\b");
    let lines = model.buffer.lines();
    let found = pattern
        .locate(lines, Position::new(0, 0), AT_OR_AFTER)
        .unwrap();
    assert_eq!(found, selection(0, 5, 9));

    let edit = pattern
        .replacement_at(lines, found, "$1_suffix $$1")
        .unwrap();
    assert!(model.apply_find_edit(edit, true));
    assert_eq!(model.content(), "🦀 preread_suffix $1 read");
    assert_eq!(model.cursor_col(), "🦀 preread_suffix $1".chars().count());
}

#[test]
fn literal_mode_keeps_dollar_signs_in_single_and_bulk_replacements() {
    let mut model = MonacoModel::new("tag tag".into(), "plaintext".into());
    let pattern = FindPattern::new("tag", &FindOptions::default()).unwrap();
    let replacement = "$1 $$ $name";

    let edit = pattern
        .replacement_at(model.buffer.lines(), selection(0, 0, 3), replacement)
        .unwrap();
    assert!(model.apply_find_edit(edit, true));
    assert_eq!(model.content(), "$1 $$ $name tag");
    assert!(model.undo());

    let edit = pattern
        .replacements(model.buffer.lines(), replacement)
        .unwrap();
    assert_eq!(edit.count, 2);
    assert!(model.apply_find_edit(edit, false));
    assert_eq!(model.content(), "$1 $$ $name $1 $$ $name");
}

#[test]
fn replace_all_preserves_crlf_and_restores_the_document_in_one_undo() {
    let original = "header\r\nitem\r\nuntouched\r\nitem\r\nfooter\r\n";
    let expected = "header\r\nitem_copy\r\nuntouched\r\nitem_copy\r\nfooter\r\n";
    let mut model = MonacoModel::new(original.into(), "plaintext".into());
    let pattern = regex(r"^(item)$");
    let caret = Position::new(0, 3);
    model.set_cursor(caret.row, caret.col);

    let lines = model.buffer.lines();
    assert_eq!(pattern.count(lines), 2);
    let edit = pattern.replacements(lines, "$1_copy").unwrap();
    assert_eq!(edit.count, 2);
    assert_eq!(
        edit.range,
        Selection::new(Position::new(1, 0), Position::new(3, 5)),
    );
    assert!(model.apply_find_edit(edit, false));
    assert_eq!(model.content(), expected);
    assert_eq!(model.cursors.main_cursor(), caret);
    assert_eq!(pattern.count(model.buffer.lines()), 0);

    assert!(model.undo());
    assert_eq!(model.content(), original);
    assert_eq!(model.cursors.main_cursor(), caret);
    assert!(!model.history.can_undo());
    assert!(model.redo());
    assert_eq!(model.content(), expected);
    assert_eq!(model.cursors.main_cursor(), caret);
    assert!(!model.history.can_redo());
}

#[test]
fn zero_width_replacement_has_its_own_undo_step_before_typing() {
    let original = "heading\r\nbody\r\n";
    let mut model = MonacoModel::new(original.into(), "plaintext".into());
    let pattern = regex("$");
    let lines = model.buffer.lines();
    let found = pattern
        .locate(lines, Position::new(1, 0), AT_OR_AFTER)
        .unwrap();
    assert_eq!(found, selection(1, 4, 4));
    assert!(pattern
        .replacement_at(lines, selection(1, 4, 5), "!")
        .is_none());
    let edit = pattern.replacement_at(lines, found, "!").unwrap();
    assert!(model.apply_find_edit(edit, true));
    assert_eq!(model.content(), "heading\r\nbody!\r\n");
    assert_eq!(model.cursors.main_cursor(), Position::new(1, 5));

    model.insert_text("x");
    assert_eq!(model.content(), "heading\r\nbody!x\r\n");
    assert!(model.undo());
    assert_eq!(model.content(), "heading\r\nbody!\r\n");
    assert!(model.undo());
    assert_eq!(model.content(), original);
    assert!(!model.history.can_undo());
}
