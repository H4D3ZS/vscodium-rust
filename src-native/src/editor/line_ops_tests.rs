//! Line operations on edge cases: first/last line, multibyte text, CRLF, and
//! undo of a line edit.

use super::comment::toggle_comment;
use super::engine::cursor::{Position, Selection};
use super::engine::model::MonacoModel;
use super::line_edit::{apply, LineEdit};
use super::line_ops::*;

fn lines(text: &str) -> Vec<String> {
    text.split('\n').map(String::from).collect()
}

fn at(row: usize, col: usize) -> Selection {
    Selection::point(Position::new(row, col))
}

fn span(a: (usize, usize), b: (usize, usize)) -> Selection {
    Selection::new(Position::new(a.0, a.1), Position::new(b.0, b.1))
}

/// Run a planned edit on a real model and return the resulting text and selection.
fn run(
    text: &str,
    sel: Selection,
    plan: impl Fn(&[String], Selection) -> Option<LineEdit>,
) -> Option<(String, Selection)> {
    let mut model = MonacoModel::new(text.to_string(), "rust".into());
    let rows = model.buffer.lines().to_vec();
    let edit = plan(&rows, sel)?;
    apply(&mut model, &edit);
    Some((model.buffer.text().to_string(), model.cursors.primary))
}

#[test]
fn move_up_and_down_stop_at_the_edges() {
    assert!(move_lines(&lines("a\nb"), at(0, 0), true).is_none());
    assert!(move_lines(&lines("a\nb"), at(1, 0), false).is_none());
    assert!(move_lines(&lines("a"), at(0, 0), true).is_none());
}

#[test]
fn move_line_swaps_and_follows_the_cursor() {
    let (text, sel) = run("a\nb\nc", at(0, 1), |l, s| move_lines(l, s, false)).unwrap();
    assert_eq!(text, "b\na\nc");
    assert_eq!(sel, at(1, 1));
    let (text, sel) = run("a\nb\nc", at(2, 0), |l, s| move_lines(l, s, true)).unwrap();
    assert_eq!(text, "a\nc\nb");
    assert_eq!(sel, at(1, 0));
}

#[test]
fn move_block_moves_every_selected_line() {
    let (text, sel) = run("a\nb\nc\nd", span((1, 0), (2, 1)), |l, s| {
        move_lines(l, s, true)
    })
    .unwrap();
    assert_eq!(text, "b\nc\na\nd");
    assert_eq!(sel, span((0, 0), (1, 1)));
}

#[test]
fn selection_ending_at_column_zero_leaves_that_line_alone() {
    let (text, _) = run("a\nb\nc", span((0, 0), (1, 0)), |l, s| {
        move_lines(l, s, false)
    })
    .unwrap();
    assert_eq!(text, "b\na\nc");
}

#[test]
fn move_keeps_crlf_and_the_unterminated_last_line() {
    let (text, _) = run("a\r\nb\r\nc", at(2, 0), |l, s| move_lines(l, s, true)).unwrap();
    assert_eq!(text, "a\r\nc\r\nb");
    let (text, _) = run("a\r\nb\r\nc", at(1, 0), |l, s| move_lines(l, s, false)).unwrap();
    assert_eq!(text, "a\r\nc\r\nb");
}

#[test]
fn move_multibyte_lines_keeps_char_columns() {
    let (text, sel) = run("héllo\nwörld ✓\nz", at(0, 3), |l, s| {
        move_lines(l, s, false)
    })
    .unwrap();
    assert_eq!(text, "wörld ✓\nhéllo\nz");
    assert_eq!(sel, at(1, 3));
}

#[test]
fn copy_line_down_selects_the_copy_and_up_stays_put() {
    let (text, sel) = run("a\nb", at(1, 0), |l, s| Some(copy_lines(l, s, false))).unwrap();
    assert_eq!(text, "a\nb\nb");
    assert_eq!(sel, at(2, 0));
    let (text, sel) = run("a\nb", at(0, 1), |l, s| Some(copy_lines(l, s, true))).unwrap();
    assert_eq!(text, "a\na\nb");
    assert_eq!(sel, at(0, 1));
}

#[test]
fn copy_last_line_in_crlf_file_terminates_the_original() {
    let (text, _) = run("a\r\nb", at(1, 0), |l, s| Some(copy_lines(l, s, false))).unwrap();
    assert_eq!(text, "a\r\nb\r\nb");
    let (text, _) = run("é\r\nü", at(0, 1), |l, s| Some(copy_lines(l, s, false))).unwrap();
    assert_eq!(text, "é\r\né\r\nü");
}

#[test]
fn delete_line_first_middle_last_and_only() {
    let del = |t: &str, row| run(t, at(row, 0), |l, s| Some(delete_lines(l, s))).unwrap();
    assert_eq!(del("a\nb\nc", 0).0, "b\nc");
    assert_eq!(del("a\nb\nc", 1).0, "a\nc");
    let (text, sel) = del("a\nb\nc", 2);
    assert_eq!(text, "a\nb");
    assert_eq!(sel.active.row, 1);
    assert_eq!(del("only", 0).0, "");
}

#[test]
fn delete_line_in_crlf_file() {
    let del = |row| {
        run("a\r\nb\r\nc", at(row, 0), |l, s| Some(delete_lines(l, s)))
            .unwrap()
            .0
    };
    assert_eq!(del(1), "a\r\nc");
    assert_eq!(del(2), "a\r\nb");
    assert_eq!(del(0), "b\r\nc");
}

#[test]
fn delete_line_clamps_the_cursor_column_to_the_new_line() {
    let (_, sel) = run("a\nxy", at(1, 2), |l, s| Some(delete_lines(l, s))).unwrap();
    assert_eq!(sel, at(0, 1));
}

#[test]
fn join_drops_leading_whitespace_and_puts_the_cursor_at_the_seam() {
    let (text, sel) = run("a\n   b\nc", at(0, 0), join_lines).unwrap();
    assert_eq!(text, "a b\nc");
    assert_eq!(sel, at(0, 1));
    assert!(
        join_lines(&lines("a\nb"), at(1, 0)).is_none(),
        "last line has nothing to join"
    );
}

#[test]
fn join_handles_multibyte_crlf_and_blank_lines() {
    assert_eq!(
        run("é\r\n  ü\r\nz", at(0, 0), join_lines).unwrap().0,
        "é ü\r\nz"
    );
    assert_eq!(run("a\n\nb", at(0, 0), join_lines).unwrap().0, "a\nb");
    assert_eq!(
        run("a\nb\nc", span((0, 0), (2, 1)), join_lines).unwrap().0,
        "a b c"
    );
}

#[test]
fn indent_and_outdent_round_trip_with_spaces() {
    let (text, sel) = run("a\n\nb", span((0, 0), (2, 1)), |l, s| {
        shift_indent(l, s, 4, false)
    })
    .unwrap();
    assert_eq!(text, "    a\n\n    b", "blank lines stay blank");
    assert_eq!(sel, span((0, 4), (2, 5)));
    let (back, _) = run(&text, span((0, 0), (2, 1)), |l, s| {
        shift_indent(l, s, 4, true)
    })
    .unwrap();
    assert_eq!(back, "a\n\nb");
}

#[test]
fn outdent_removes_one_level_only_and_never_more_than_exists() {
    assert_eq!(
        run("        a", at(0, 8), |l, s| shift_indent(l, s, 4, true))
            .unwrap()
            .0,
        "    a"
    );
    assert_eq!(
        run("  a", at(0, 2), |l, s| shift_indent(l, s, 4, true))
            .unwrap()
            .0,
        "a"
    );
    assert!(shift_indent(&lines("a"), at(0, 0), 4, true).is_none());
    assert_eq!(
        run("\ta", at(0, 1), |l, s| shift_indent(l, s, 4, true))
            .unwrap()
            .0,
        "a"
    );
}

#[test]
fn indent_uses_tabs_in_tab_indented_blocks_and_keeps_crlf() {
    assert_eq!(
        run("\ta\n\tb", span((0, 0), (1, 1)), |l, s| shift_indent(
            l, s, 4, false
        ))
        .unwrap()
        .0,
        "\t\ta\n\t\tb"
    );
    assert_eq!(
        run("é\r\nü", span((0, 0), (1, 1)), |l, s| shift_indent(
            l, s, 2, false
        ))
        .unwrap()
        .0,
        "  é\r\n  ü"
    );
}

#[test]
fn comment_toggles_per_language() {
    let on = |text: &str, lang: &str| {
        let mut m = MonacoModel::new(text.into(), lang.into());
        let rows = m.buffer.lines().to_vec();
        let edit = toggle_comment(&rows, span((0, 0), (rows.len() - 1, 1)), lang)?;
        apply(&mut m, &edit);
        Some(m.buffer.text().to_string())
    };
    assert_eq!(on("a\nb", "rust").unwrap(), "// a\n// b");
    assert_eq!(on("a", "python").unwrap(), "# a");
    assert_eq!(on("a", "sql").unwrap(), "-- a");
    assert_eq!(on("<p>", "html").unwrap(), "<!-- <p> -->");
    assert_eq!(on("a{}", "css").unwrap(), "/* a{} */");
    assert!(on("{}", "json").is_none(), "JSON has no comments");
}

#[test]
fn comment_toggle_round_trips_and_skips_blank_lines() {
    let sel = span((0, 0), (3, 1));
    let (text, _) = run("    a\n\n    b\n  c", sel, |l, s| {
        toggle_comment(l, s, "rust")
    })
    .unwrap();
    assert_eq!(text, "  //   a\n\n  //   b\n  // c");
    let (back, _) = run(&text, sel, |l, s| toggle_comment(l, s, "rust")).unwrap();
    assert_eq!(back, "    a\n\n    b\n  c");
}

#[test]
fn comment_toggle_in_crlf_and_multibyte() {
    let (text, _) = run("é\r\nü", span((0, 0), (1, 1)), |l, s| {
        toggle_comment(l, s, "rust")
    })
    .unwrap();
    assert_eq!(text, "// é\r\n// ü");
    // Mixed: one commented line means the block is commented, not uncommented.
    let (text, _) = run("// a\nb", span((0, 0), (1, 1)), |l, s| {
        toggle_comment(l, s, "rust")
    })
    .unwrap();
    assert_eq!(text, "// // a\n// b");
}

#[test]
fn a_line_edit_is_one_undo_step() {
    let mut model = MonacoModel::new("a\nb\nc".into(), "rust".into());
    let rows = model.buffer.lines().to_vec();
    let edit = move_lines(&rows, at(0, 0), false).unwrap();
    assert!(apply(&mut model, &edit));
    assert_eq!(model.buffer.text(), "b\na\nc");
    assert!(model.undo());
    assert_eq!(model.buffer.text(), "a\nb\nc");
    assert_eq!(model.cursors.primary, at(0, 0));
    assert!(model.redo());
    assert_eq!(model.buffer.text(), "b\na\nc");
}
