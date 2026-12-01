//! Expand / shrink selection. LSP `selectionRange` chains win when the server
//! answers; otherwise a word -> brackets -> line -> block -> document ladder.

use super::engine::cursor::{Position, Selection};
use super::line_edit::{char_len, strip};

/// Largest document (chars) scanned for bracket pairs.
const MAX_SCAN_CHARS: usize = 500_000;

type Span = (Position, Position);

fn span(sel: Selection) -> Span {
    (sel.start(), sel.end())
}

fn to_sel((a, b): Span) -> Selection {
    Selection::new(a, b)
}

fn offsets(lines: &[String]) -> Vec<usize> {
    let mut acc = 0;
    lines
        .iter()
        .map(|l| {
            let o = acc;
            acc += char_len(l) + 1;
            o
        })
        .collect()
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn word_span(lines: &[String], s: Span) -> Option<Span> {
    if s.0.row != s.1.row {
        return None;
    }
    let chars: Vec<char> = strip(&lines[s.0.row]).chars().collect();
    let (mut a, mut b) = (s.0.col.min(chars.len()), s.1.col.min(chars.len()));
    while a > 0 && word_char(chars[a - 1]) {
        a -= 1;
    }
    while b < chars.len() && word_char(chars[b]) {
        b += 1;
    }
    (a < b).then(|| (Position::new(s.0.row, a), Position::new(s.0.row, b)))
}

/// Every bracket pair as (open position, close position).
fn bracket_pairs(lines: &[String]) -> Vec<Span> {
    if lines.iter().map(|l| l.len()).sum::<usize>() > MAX_SCAN_CHARS {
        return Vec::new();
    }
    let mut stack: Vec<(char, Position)> = Vec::new();
    let mut pairs = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        for (col, c) in strip(line).chars().enumerate() {
            match c {
                '(' | '[' | '{' => stack.push((c, Position::new(row, col))),
                ')' | ']' | '}' => {
                    let want = match c {
                        ')' => '(',
                        ']' => '[',
                        _ => '{',
                    };
                    if let Some(i) = stack.iter().rposition(|(o, _)| *o == want) {
                        let (_, open) = stack[i];
                        stack.truncate(i);
                        pairs.push((open, Position::new(row, col)));
                    }
                }
                _ => {}
            }
        }
    }
    pairs
}

fn fallback_candidates(lines: &[String], s: Span) -> Vec<Span> {
    let mut out = Vec::new();
    out.extend(word_span(lines, s));
    for (open, close) in bracket_pairs(lines) {
        out.push((Position::new(open.row, open.col + 1), close));
        out.push((open, Position::new(close.row, close.col + 1)));
    }
    let (a, b) = (s.0.row, s.1.row);
    let row = strip(&lines[a]);
    let indent = row.chars().take_while(|c| c.is_whitespace()).count();
    out.push((
        Position::new(a, indent),
        Position::new(a, row.trim_end().chars().count()),
    ));
    out.push((Position::new(a, 0), Position::new(b, char_len(&lines[b]))));
    out.push((
        Position::new(0, 0),
        Position::new(lines.len() - 1, char_len(&lines[lines.len() - 1])),
    ));
    out
}

/// The smallest candidate that strictly contains `cur`.
fn smallest_around(lines: &[String], cur: Span, cands: Vec<Span>) -> Option<Span> {
    let pre = offsets(lines);
    let off = |p: Position| pre.get(p.row).copied().unwrap_or(0) + p.col;
    cands
        .into_iter()
        .filter(|c| c.0 <= cur.0 && c.1 >= cur.1 && *c != cur && c.0 < c.1)
        .min_by_key(|c| off(c.1).saturating_sub(off(c.0)))
}

/// One step larger than `current`, preferring the LSP chain `lsp`.
pub fn expand(lines: &[String], current: Selection, lsp: &[Selection]) -> Option<Selection> {
    if lines.is_empty() {
        return None;
    }
    let cur = span(current);
    let from_lsp = smallest_around(lines, cur, lsp.iter().map(|s| span(*s)).collect());
    from_lsp
        .or_else(|| smallest_around(lines, cur, fallback_candidates(lines, cur)))
        .map(to_sel)
}

/// Remembers the selections an expand walked through, so shrink can undo them.
#[derive(Clone, Debug, Default)]
pub struct ExpandStack {
    stack: Vec<Selection>,
    last: Option<Selection>,
}

impl ExpandStack {
    /// Record that `from` was expanded to `to`. A selection the user changed in
    /// between starts a fresh history.
    pub fn pushed(&mut self, from: Selection, to: Selection) {
        if self.last.map(span) != Some(span(from)) {
            self.stack.clear();
        }
        self.stack.push(from);
        self.last = Some(to);
    }

    /// The selection to shrink `current` to, if `current` is where the last
    /// expand ended.
    pub fn shrink(&mut self, current: Selection) -> Option<Selection> {
        if self.last.map(span) != Some(span(current)) {
            self.stack.clear();
            self.last = None;
            return None;
        }
        let prev = self.stack.pop()?;
        self.last = Some(prev);
        Some(prev)
    }
}

/// LSP positions count UTF-16 units; the editor counts chars.
pub fn char_to_utf16(line: &str, col: usize) -> usize {
    line.chars().take(col).map(char::len_utf16).sum()
}

pub fn utf16_to_char(line: &str, units: usize) -> usize {
    let mut seen = 0;
    for (i, c) in line.chars().enumerate() {
        if seen >= units {
            return i;
        }
        seen += c.len_utf16();
    }
    line.chars().count()
}
