use std::path::Path;
use vscodium_rust::app_state::{EditorState, HadesNativeState, OpenTab};
use vscodium_rust::editor::Position;

fn tab(path: &Path, text: &str) -> OpenTab {
    OpenTab::new(
        path.to_string_lossy().into_owned(),
        path.file_name().unwrap().to_string_lossy().into_owned(),
        text.to_owned(),
    )
}

fn find_state(path: &Path, text: &str) -> HadesNativeState {
    let mut state = HadesNativeState::new();
    state.editor = EditorState::default();
    state.editor.tabs.push(tab(path, text));
    state.editor.active_idx = Some(0);
    state.toggle_find_bar();
    state.find.query = "cat".into();
    state.update_find_matches();
    state
}

#[test]
fn find_navigation_selects_adjacent_unicode_matches_and_wraps() {
    let mut state = find_state(Path::new("find.txt"), "é🐱catcat\r\ncat\r\n");
    assert_eq!(state.find.match_count, 3);

    state.find_next();
    let first = state.active_tab().unwrap().model.cursors.primary;
    assert_eq!(first.start(), Position::new(0, 2));
    assert_eq!(first.end(), Position::new(0, 5));
    state.find_next();
    assert_eq!(state.active_tab().unwrap().cursor_col, 8);
    state.find_prev();
    assert_eq!(state.active_tab().unwrap().model.cursors.primary, first);
    state.find_prev();
    assert_eq!(state.active_tab().unwrap().cursor_row, 1);
    state.find_next();
    assert_eq!(state.active_tab().unwrap().model.cursors.primary, first);
}

#[test]
fn replace_next_survives_typing_undo_redo_and_save() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("find.txt");
    let original = "🦀catcat";
    std::fs::write(&path, original).unwrap();
    let mut state = find_state(&path, original);
    state.find.replace = "猫".into();
    state.find_next();
    state.replace_next();
    assert_eq!(state.find.match_count, 1);

    let document = state.active_tab_mut().unwrap();
    assert_eq!(document.content(), "🦀猫cat");
    assert_eq!(document.model.content(), document.content());
    assert_eq!(document.cursor_col, 2);
    assert!(document.lsp_dirty_at.is_some());
    assert!(document.dirty);
    assert!(document.undo());
    assert_eq!(document.content(), original);
    assert!(!document.dirty);
    assert!(document.redo());
    document.insert_text("!");
    document.save_to_disk().unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), "🦀猫!cat");
}

#[test]
fn replace_all_edits_the_active_split_in_one_undo_step() {
    let original = "cat\r\nkeep\r\ncat";
    let mut state = find_state(Path::new("left.txt"), "cat remains here");
    state
        .editor
        .secondary_tabs
        .push(tab(Path::new("right.txt"), original));
    state.editor.active_secondary_idx = Some(0);
    state.editor.is_split = true;
    state.editor.active_pane = 1;
    state.find.replace = "$1".into(); // Literal replacement with regex disabled.
    state.replace_all();

    assert_eq!(state.editor.tabs[0].content(), "cat remains here");
    assert_eq!(state.find.match_count, 0);
    let document = state.active_tab_mut().unwrap();
    assert_eq!(document.content(), "$1\r\nkeep\r\n$1");
    assert!(document.undo());
    assert_eq!(document.content(), original);
    assert!(!document.undo());
}
