//! A line-granular edit: rows `first..=last` are replaced by `text`, and the
//! primary selection becomes `sel`. Line operations only plan one of these
//! (pure, testable on `&[String]`); `apply` commits it as a single undo step.
//!
//! Rows are raw buffer lines, so a CRLF file carries a trailing `\r` on every
//! row except the last. `rows_to_text` puts the terminators back.

use super::engine::cursor::{CursorSet, Position, Selection};
use super::engine::history::{EditOperation, Transaction};
use super::engine::model::MonacoModel;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineEdit {
    pub first: usize,
    pub last: usize,
    pub text: String,
    pub sel: Selection,
}

/// True when the file uses CRLF (any row before the last ends in `\r`).
pub fn is_crlf(lines: &[String]) -> bool {
    lines.len() > 1 && lines[..lines.len() - 1].iter().any(|l| l.ends_with('\r'))
}

/// A row without its `\r`.
pub fn strip(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

pub fn char_len(line: &str) -> usize {
    strip(line).chars().count()
}

/// Join `rows` (no terminators) back into buffer text. `includes_last` says the
/// final row is the file's last, which has no terminator.
pub fn rows_to_text(rows: &[String], includes_last: bool, crlf: bool) -> String {
    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(row);
        if crlf && !(includes_last && i + 1 == rows.len()) {
            out.push('\r');
        }
    }
    out
}

/// Rows a selection touches. A multi-line selection that ends at column 0 does
/// not include its last row (matches VS Code).
pub fn touched_rows(sel: Selection) -> (usize, usize) {
    let (s, e) = (sel.start(), sel.end());
    if e.row > s.row && e.col == 0 {
        (s.row, e.row - 1)
    } else {
        (s.row, e.row)
    }
}

/// Commit `edit` to the model as one undoable transaction. Returns false when
/// it would change nothing.
pub fn apply(model: &mut MonacoModel, edit: &LineEdit) -> bool {
    let first_off = model.buffer.position_to_offset(edit.first, 0);
    let end_off = model.buffer.position_to_offset(edit.last, usize::MAX);
    let old = model.buffer.text()[first_off..end_off].to_string();
    let before = model.cursors.clone();
    let mut after = CursorSet::default();
    after.primary = edit.sel;
    if old == edit.text {
        model.cursors = after;
        return false;
    }
    model.ghost_text.clear();
    model.buffer.delete(first_off, end_off - first_off);
    model.buffer.insert(first_off, &edit.text);
    let last_chars = old.rsplit('\n').next().map_or(0, |l| l.chars().count());
    model.history.push_transaction(Transaction {
        operations: vec![EditOperation {
            start_pos: Position::new(edit.first, 0),
            end_pos: Position::new(edit.last, last_chars),
            inserted_text: edit.text.clone(),
            deleted_text: old,
        }],
        before_cursors: before,
        after_cursors: after.clone(),
        timestamp_ms: chrono::Local::now().timestamp_millis() as u64,
    });
    model.cursors = after;
    model.folding.compute_from_lines(model.buffer.lines());
    true
}
