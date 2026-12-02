//! Native port of the deterministic, locale-independent Sort Lines commands.

use super::engine::cursor::{Position, Selection};
use super::line_edit::{is_crlf, rows_to_text, strip, LineEdit};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortLines {
    Ascending,
    Descending,
    Unique,
    Shortest,
    Longest,
    ShortestVariable,
    LongestVariable,
    RemoveDuplicates,
    OnlyDuplicates,
    OnlyNonDuplicates,
}

pub(crate) const COMMANDS: &[(&str, &str, SortLines)] = &[
    (
        "sortLines.sortLines",
        "Sort Lines: Ascending",
        SortLines::Ascending,
    ),
    (
        "sortLines.sortLinesReverse",
        "Sort Lines: Descending",
        SortLines::Descending,
    ),
    (
        "sortLines.sortLinesUnique",
        "Sort Lines: Unique Ascending",
        SortLines::Unique,
    ),
    (
        "sortLines.sortLinesLineLength",
        "Sort Lines: Shortest First",
        SortLines::Shortest,
    ),
    (
        "sortLines.sortLinesLineLengthReverse",
        "Sort Lines: Longest First",
        SortLines::Longest,
    ),
    (
        "sortLines.sortLinesVariableLength",
        "Sort Lines: Shortest Variable First",
        SortLines::ShortestVariable,
    ),
    (
        "sortLines.sortLinesVariableLengthReverse",
        "Sort Lines: Longest Variable First",
        SortLines::LongestVariable,
    ),
    (
        "sortLines.removeDuplicateLines",
        "Sort Lines: Remove Duplicates",
        SortLines::RemoveDuplicates,
    ),
    (
        "sortLines.keepOnlyDuplicateLines",
        "Sort Lines: Keep Duplicates",
        SortLines::OnlyDuplicates,
    ),
    (
        "sortLines.keepOnlyNotDuplicateLines",
        "Sort Lines: Keep Non-Duplicates",
        SortLines::OnlyNonDuplicates,
    ),
];

/// The upstream default includes the end row even when it ends at column zero.
pub(crate) fn prepare(lines: &[String], selection: Selection, mode: SortLines) -> Option<LineEdit> {
    let start = selection.start().row;
    let end = selection.end().row;
    if start >= end {
        return None;
    }

    let original = lines.get(start..=end)?;
    let mut rows: Vec<&str> = original.iter().map(|line| strip(line)).collect();
    mode.transform(&mut rows);
    if rows
        .iter()
        .copied()
        .eq(original.iter().map(|line| strip(line)))
    {
        return None;
    }

    let first = Position::new(start, 0);
    if rows.is_empty() {
        rows.push("");
    }
    let last = Position::new(start + rows.len() - 1, rows.last()?.chars().count());
    let sel = if selection.anchor == selection.start() {
        Selection::new(first, last)
    } else {
        Selection::new(last, first)
    };
    let rows = rows.into_iter().map(str::to_owned).collect::<Vec<_>>();
    Some(LineEdit {
        first: start,
        last: end,
        text: rows_to_text(&rows, end + 1 == lines.len(), is_crlf(lines)),
        sel,
    })
}

impl SortLines {
    fn transform(self, rows: &mut Vec<&str>) {
        match self {
            Self::Ascending | Self::Unique => {
                rows.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
                if self == Self::Unique {
                    rows.dedup();
                }
            }
            Self::Descending => rows.sort_by(|a, b| b.encode_utf16().cmp(a.encode_utf16())),
            Self::Shortest => rows.sort_by_cached_key(|row| row.chars().count()),
            Self::Longest => rows.sort_by_cached_key(|row| Reverse(row.chars().count())),
            Self::ShortestVariable => rows.sort_by_cached_key(|row| variable_length(row)),
            Self::LongestVariable => rows.sort_by_cached_key(|row| Reverse(variable_length(row))),
            Self::RemoveDuplicates => retain_first(rows),
            Self::OnlyDuplicates => {
                let mut seen = HashSet::new();
                rows.retain(|row| !seen.insert(*row));
                retain_first(rows);
            }
            Self::OnlyNonDuplicates => {
                let mut counts = HashMap::new();
                for row in rows.iter() {
                    *counts.entry(*row).or_insert(0usize) += 1;
                }
                rows.retain(|row| counts.get(row) == Some(&1));
            }
        }
    }
}

fn retain_first(rows: &mut Vec<&str>) {
    let mut seen = HashSet::new();
    rows.retain(|row| seen.insert(*row));
}

fn variable_length(row: &str) -> usize {
    row.rsplit_once('=')
        .map(|(name, _)| name)
        .filter(|name| !name.is_empty())
        .unwrap_or(row)
        .chars()
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::line_edit::apply;

    #[derive(serde::Deserialize)]
    struct Fixture {
        name: String,
        input: String,
        expected: HashMap<String, String>,
    }

    #[test]
    fn matches_pinned_upstream_fixtures_for_every_ported_command() {
        let fixtures: Vec<Fixture> =
            serde_json::from_str(include_str!("../../tests/fixtures/sort_lines.json")).unwrap();
        for fixture in fixtures {
            for (id, _, mode) in COMMANDS {
                let mut model =
                    crate::editor::MonacoModel::new(fixture.input.clone(), "plaintext".into());
                let lines = model.buffer.lines();
                let end = Position::new(lines.len() - 1, lines.last().unwrap().chars().count());
                let selection = Selection::new(Position::new(0, 0), end);
                if let Some(edit) = prepare(lines, selection, *mode) {
                    assert!(apply(&mut model, &edit));
                }
                let key = id.strip_prefix("sortLines.").unwrap();
                assert_eq!(
                    model.content(),
                    fixture.expected[key],
                    "{} {id}",
                    fixture.name
                );
            }
        }
    }

    #[test]
    fn selected_rows_preserve_crlf_and_undo() {
        let mut model = crate::editor::MonacoModel::new(
            "before\r\nZulu\r\nAlpha\r\nafter".into(),
            "plaintext".into(),
        );
        let selection = Selection::new(Position::new(1, 0), Position::new(2, 0));
        let edit = prepare(model.buffer.lines(), selection, SortLines::Ascending).unwrap();
        assert!(apply(&mut model, &edit));
        assert_eq!(model.content(), "before\r\nAlpha\r\nZulu\r\nafter");
        assert!(model.undo());
        assert_eq!(model.content(), "before\r\nZulu\r\nAlpha\r\nafter");
    }
}
