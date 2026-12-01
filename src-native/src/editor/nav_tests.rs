//! Expand/shrink selection and back/forward history.

use super::engine::cursor::{Position, Selection};
use super::nav_history::{ClosedTab, ClosedTabs, NavEntry, NavHistory};
use super::selection_expand::{char_to_utf16, expand, utf16_to_char, ExpandStack};

fn lines(text: &str) -> Vec<String> {
    text.split('\n').map(String::from).collect()
}

fn sel(a: (usize, usize), b: (usize, usize)) -> Selection {
    Selection::new(Position::new(a.0, a.1), Position::new(b.0, b.1))
}

fn text_of(lines: &[String], s: Selection) -> String {
    let (a, b) = (s.start(), s.end());
    let mut out = String::new();
    for row in a.row..=b.row {
        let chars: Vec<char> = lines[row].trim_end_matches('\r').chars().collect();
        let from = if row == a.row { a.col } else { 0 };
        let to = if row == b.row { b.col } else { chars.len() };
        out.extend(&chars[from..to]);
        if row < b.row {
            out.push('\n');
        }
    }
    out
}

#[test]
fn expand_climbs_word_brackets_line_and_document() {
    let src = lines("fn main() {\n    let x = foo(a, bar);\n}");
    let mut cur = sel((1, 21), (1, 21)); // inside `bar`
    let mut seen = Vec::new();
    while let Some(next) = expand(&src, cur, &[]) {
        seen.push(text_of(&src, next));
        cur = next;
    }
    assert_eq!(seen[0], "bar");
    assert_eq!(seen[1], "a, bar");
    assert_eq!(seen[2], "(a, bar)");
    assert!(seen.contains(&"let x = foo(a, bar);".to_string()));
    assert_eq!(
        seen.last().unwrap(),
        "fn main() {\n    let x = foo(a, bar);\n}"
    );
    // Strictly growing: no step repeats.
    let mut unique = seen.clone();
    unique.dedup();
    assert_eq!(unique.len(), seen.len());
}

#[test]
fn expand_handles_multibyte_and_unbalanced_brackets() {
    let src = lines("ñandú(x))");
    let first = expand(&src, sel((0, 6), (0, 6)), &[]).unwrap();
    assert_eq!(text_of(&src, first), "x");
    let second = expand(&src, first, &[]).unwrap();
    assert_eq!(text_of(&src, second), "(x)");
    assert_eq!(expand(&lines(""), sel((0, 0), (0, 0)), &[]), None);
}

#[test]
fn lsp_chain_is_preferred_over_the_fallback() {
    let src = lines("let value = compute(a, b);");
    let cursor = sel((0, 14), (0, 14));
    // The server says the call expression `compute(a, b)` is next.
    let chain = [sel((0, 12), (0, 25)), sel((0, 0), (0, 26))];
    let next = expand(&src, cursor, &chain).unwrap();
    assert_eq!(text_of(&src, next), "compute(a, b)");
    // Without a useful chain the word comes first.
    let word = expand(&src, cursor, &[]).unwrap();
    assert_eq!(text_of(&src, word), "compute");
}

#[test]
fn shrink_walks_back_through_the_expansion() {
    let src = lines("f(a, bar)");
    let start = sel((0, 6), (0, 6));
    let mut stack = ExpandStack::default();
    let one = expand(&src, start, &[]).unwrap();
    stack.pushed(start, one);
    let two = expand(&src, one, &[]).unwrap();
    stack.pushed(one, two);
    assert_eq!(stack.shrink(two), Some(one));
    assert_eq!(stack.shrink(one), Some(start));
    assert_eq!(stack.shrink(start), None, "nothing left to undo");
}

#[test]
fn shrink_forgets_history_when_the_selection_moved() {
    let src = lines("f(a, bar)");
    let start = sel((0, 6), (0, 6));
    let mut stack = ExpandStack::default();
    let one = expand(&src, start, &[]).unwrap();
    stack.pushed(start, one);
    assert_eq!(stack.shrink(sel((0, 0), (0, 1))), None);
    assert_eq!(stack.shrink(one), None, "history was dropped");
}

#[test]
fn utf16_columns_round_trip_around_astral_chars() {
    let line = "a😀b";
    assert_eq!(char_to_utf16(line, 2), 3);
    assert_eq!(utf16_to_char(line, 3), 2);
    assert_eq!(utf16_to_char(line, 99), 3);
}

fn entry(path: &str, row: usize) -> NavEntry {
    NavEntry {
        path: path.into(),
        row,
        col: 0,
    }
}

#[test]
fn history_goes_back_and_forward_across_files() {
    let mut h = NavHistory::default();
    h.record(entry("a.rs", 1));
    h.record(entry("b.rs", 5));
    let back = h.back(entry("c.rs", 9)).unwrap();
    assert_eq!(back, entry("b.rs", 5));
    let back = h.back(back).unwrap();
    assert_eq!(back, entry("a.rs", 1));
    assert!(h.back(back.clone()).is_none());
    let fwd = h.forward(back).unwrap();
    assert_eq!(fwd, entry("b.rs", 5));
    assert_eq!(h.forward(fwd).unwrap(), entry("c.rs", 9));
}

#[test]
fn a_new_jump_clears_forward_history_and_replays_are_not_recorded() {
    let mut h = NavHistory::default();
    h.record(entry("a.rs", 1));
    let _ = h.back(entry("b.rs", 2));
    assert!(h.can_forward());
    h.replaying = true;
    h.record(entry("x.rs", 0));
    assert!(h.can_forward(), "replay must not touch history");
    h.replaying = false;
    h.record(entry("c.rs", 3));
    assert!(!h.can_forward());
}

#[test]
fn history_skips_duplicates_and_is_bounded() {
    let mut h = NavHistory::default();
    h.record(entry("a.rs", 1));
    h.record(entry("a.rs", 1));
    assert_eq!(h.back(entry("z.rs", 0)), Some(entry("a.rs", 1)));
    assert!(h.back(entry("a.rs", 1)).is_none());
    for i in 0..500 {
        h.record(entry("f.rs", i));
    }
    let mut steps = 0;
    let mut here = entry("end.rs", 0);
    while let Some(prev) = h.back(here.clone()) {
        here = prev;
        steps += 1;
    }
    assert!(steps <= 100, "history kept {steps} entries");
}

#[test]
fn forget_drops_entries_for_a_deleted_file() {
    let mut h = NavHistory::default();
    h.record(entry("gone.rs", 1));
    h.record(entry("kept.rs", 2));
    h.forget("gone.rs");
    assert_eq!(h.back(entry("x.rs", 0)), Some(entry("kept.rs", 2)));
    assert!(h.back(entry("kept.rs", 2)).is_none());
}

#[test]
fn closed_tabs_reopen_newest_first_without_duplicates_and_are_bounded() {
    let tab = |p: &str| ClosedTab {
        path: p.into(),
        row: 0,
        col: 0,
        index: 0,
        pinned: false,
    };
    let mut c = ClosedTabs::default();
    c.push(tab("a"));
    c.push(tab("b"));
    c.push(tab("a"));
    assert_eq!(c.len(), 2);
    assert_eq!(c.pop().unwrap().path, "a");
    assert_eq!(c.pop().unwrap().path, "b");
    assert!(c.pop().is_none());
    for i in 0..100 {
        c.push(tab(&format!("f{i}")));
    }
    assert_eq!(c.len(), 20);
}
