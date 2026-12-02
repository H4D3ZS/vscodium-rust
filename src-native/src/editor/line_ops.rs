//! Pure line operations: move/copy/delete/join and indent/outdent. Each takes
//! the buffer rows and the primary selection and plans a `LineEdit`; `None`
//! means the operation is a no-op there (first line moving up, and so on).

use super::engine::cursor::{Position, Selection};
use super::line_edit::{char_len, is_crlf, rows_to_text, strip, touched_rows, LineEdit};

fn shift_rows(sel: Selection, delta: isize) -> Selection {
    let mv = |p: Position| Position::new((p.row as isize + delta) as usize, p.col);
    Selection::new(mv(sel.anchor), mv(sel.active))
}

fn rows_of(lines: &[String], a: usize, b: usize) -> Vec<String> {
    lines[a..=b].iter().map(|l| strip(l).to_string()).collect()
}

/// Move the touched rows one row up or down.
pub fn move_lines(lines: &[String], sel: Selection, up: bool) -> Option<LineEdit> {
    let (a, b) = touched_rows(sel);
    let (first, last, rows, delta) = if up {
        if a == 0 {
            return None;
        }
        let mut rows = rows_of(lines, a, b);
        rows.push(strip(&lines[a - 1]).to_string());
        (a - 1, b, rows, -1)
    } else {
        if b + 1 >= lines.len() {
            return None;
        }
        let mut rows = vec![strip(&lines[b + 1]).to_string()];
        rows.extend(rows_of(lines, a, b));
        (a, b + 1, rows, 1)
    };
    let text = rows_to_text(&rows, last + 1 == lines.len(), is_crlf(lines));
    Some(LineEdit {
        first,
        last,
        text,
        sel: shift_rows(sel, delta),
    })
}

/// Duplicate the touched rows above (`up`, selection stays on the upper copy)
/// or below (selection moves to the lower copy).
pub fn copy_lines(lines: &[String], sel: Selection, up: bool) -> LineEdit {
    let (a, b) = touched_rows(sel);
    let block = rows_of(lines, a, b);
    let n = block.len();
    let rows: Vec<String> = block.iter().chain(block.iter()).cloned().collect();
    let text = rows_to_text(&rows, b + 1 == lines.len(), is_crlf(lines));
    let sel = if up { sel } else { shift_rows(sel, n as isize) };
    LineEdit {
        first: a,
        last: b,
        text,
        sel,
    }
}

/// Delete the touched rows, including their line break.
pub fn delete_lines(lines: &[String], sel: Selection) -> LineEdit {
    let (a, b) = touched_rows(sel);
    let crlf = is_crlf(lines);
    let col = sel.active.col;
    let at = |row: usize, text: &str| {
        Selection::point(Position::new(row, col.min(text.chars().count())))
    };
    if b + 1 < lines.len() {
        let next = strip(&lines[b + 1]).to_string();
        let text = rows_to_text(std::slice::from_ref(&next), b + 2 == lines.len(), crlf);
        LineEdit {
            first: a,
            last: b + 1,
            text,
            sel: at(a, &next),
        }
    } else if a > 0 {
        let prev = strip(&lines[a - 1]).to_string();
        let sel = at(a - 1, &prev);
        LineEdit {
            first: a - 1,
            last: b,
            text: rows_to_text(&[prev], true, crlf),
            sel,
        }
    } else {
        LineEdit {
            first: 0,
            last: b,
            text: String::new(),
            sel: Selection::point(Position::new(0, 0)),
        }
    }
}

/// Join the touched rows (or the cursor row with the next) into one, dropping
/// the next rows' leading whitespace and separating with a single space.
pub fn join_lines(lines: &[String], sel: Selection) -> Option<LineEdit> {
    let (a, mut b) = touched_rows(sel);
    if a == b {
        b += 1;
    }
    if b >= lines.len() {
        return None;
    }
    let mut joined = strip(&lines[a]).to_string();
    let mut join_col = joined.chars().count();
    for row in a + 1..=b {
        let next = strip(&lines[row]).trim_start();
        join_col = joined.chars().count();
        if !next.is_empty() {
            if !joined.is_empty() && !joined.ends_with(char::is_whitespace) {
                joined.push(' ');
            }
            joined.push_str(next);
        }
    }
    let text = rows_to_text(&[joined.clone()], b + 1 == lines.len(), is_crlf(lines));
    let end = Position::new(a, join_col);
    let sel = if sel.is_empty() {
        Selection::point(end)
    } else {
        Selection::new(
            Position::new(a, sel.start().col.min(joined.chars().count())),
            end,
        )
    };
    Some(LineEdit {
        first: a,
        last: b,
        text,
        sel,
    })
}

/// Indent (`out == false`) or outdent the touched rows by one level: a tab if
/// the block is tab-indented, otherwise `tab_size` spaces.
pub fn shift_indent(
    lines: &[String],
    sel: Selection,
    tab_size: usize,
    out: bool,
) -> Option<LineEdit> {
    shift_indent_with_style(lines, sel, tab_size, out, None)
}

pub(crate) fn shift_indent_with_style(
    lines: &[String],
    sel: Selection,
    tab_size: usize,
    out: bool,
    insert_spaces: Option<bool>,
) -> Option<LineEdit> {
    let (a, b) = touched_rows(sel);
    let tabs = insert_spaces.map_or_else(
        || {
            lines[a..=b]
                .iter()
                .find(|l| !strip(l).trim().is_empty())
                .is_some_and(|l| l.starts_with('\t'))
        },
        |spaces| !spaces,
    );
    let unit = if tabs {
        "\t".to_string()
    } else {
        " ".repeat(tab_size.max(1))
    };
    let mut delta = Vec::with_capacity(b - a + 1);
    let mut rows = Vec::with_capacity(b - a + 1);
    for line in &lines[a..=b] {
        let line = strip(line);
        if out {
            let n = if line.starts_with('\t') {
                1
            } else {
                line.chars()
                    .take(unit.len())
                    .take_while(|c| *c == ' ')
                    .count()
            };
            delta.push(-(n as isize));
            rows.push(line[n..].to_string());
        } else if line.trim().is_empty() {
            delta.push(0);
            rows.push(line.to_string());
        } else {
            delta.push(unit.chars().count() as isize);
            rows.push(format!("{unit}{line}"));
        }
    }
    if delta.iter().all(|d| *d == 0) {
        return None;
    }
    let adjust = |p: Position| {
        if !(a..=b).contains(&p.row) {
            return p;
        }
        let col = (p.col as isize + delta[p.row - a]).max(0) as usize;
        Position::new(p.row, col.min(char_len(&rows[p.row - a])))
    };
    let text = rows_to_text(&rows, b + 1 == lines.len(), is_crlf(lines));
    Some(LineEdit {
        first: a,
        last: b,
        text,
        sel: Selection::new(adjust(sel.anchor), adjust(sel.active)),
    })
}
