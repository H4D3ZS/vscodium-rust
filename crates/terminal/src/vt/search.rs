//! Search the terminal grid without materializing scrollback as text.

use super::{Cell, Terminal};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    /// Row in history followed by the live screen, or in the alternate screen.
    pub row: usize,
    pub start_column: usize,
    /// Exclusive cell column, including a wide character's continuation cell.
    pub end_column: usize,
    pub history_rows: usize,
}

pub struct SearchPattern {
    chars: Vec<char>,
    prefix: Vec<usize>,
}

impl SearchPattern {
    pub fn new(query: &str) -> Self {
        let chars: Vec<_> = query.chars().collect();
        let mut prefix = vec![0; chars.len()];
        let mut matched = 0;
        for i in 1..chars.len() {
            matched = advance(&chars, &prefix, matched, chars[i]);
            prefix[i] = matched;
        }
        Self { chars, prefix }
    }

    /// Find the next case-sensitive match, wrapping to the beginning once.
    /// A new search starts at the first live row. Matches stay within a row.
    pub fn find_next(
        &self,
        terminal: &Terminal,
        after: Option<(usize, usize)>,
    ) -> Option<SearchMatch> {
        if self.chars.is_empty() {
            return None;
        }

        let history_rows = if terminal.in_alternate_screen() {
            0
        } else {
            terminal.scrollback_len()
        };
        let total = history_rows + terminal.size().0;
        let (row, col) = after.unwrap_or((history_rows, 0));
        let row = row.min(total - 1);
        let find = |row, start, before: Option<usize>| {
            let cells = terminal.buffer_row(row)?;
            let end = before.unwrap_or(cells.len()).min(cells.len());
            let span = self.find_in_row(cells, start..end)?;
            Some(SearchMatch {
                row,
                start_column: span.start,
                end_column: span.end,
                history_rows,
            })
        };
        find(row, col, None)
            .or_else(|| {
                ((row + 1)..total)
                    .chain(0..row)
                    .find_map(|row| find(row, 0, None))
            })
            .or_else(|| find(row, 0, Some(col)))
    }

    /// The range restricts match starts. A match that starts before the
    /// anchor can extend past it when navigation wraps.
    fn find_in_row(&self, cells: &[Cell], starts: Range<usize>) -> Option<Range<usize>> {
        if starts.is_empty() || cells.len() - starts.start < self.chars.len() {
            return None;
        }

        let mut matched = 0;
        for (column, cell) in cells.iter().enumerate().skip(starts.start) {
            if cell.is_wide_continuation() {
                continue;
            }
            matched = advance(&self.chars, &self.prefix, matched, cell.ch);
            if matched == self.chars.len() {
                // Recover the first column only on a hit, so scanning needs
                // no per-row text buffer or character-to-column allocation.
                let (first, _) = cells[..=column]
                    .iter()
                    .enumerate()
                    .rev()
                    .filter(|(_, cell)| !cell.is_wide_continuation())
                    .nth(matched - 1)?;
                let end = column + 1 + usize::from(cell.is_wide());
                return (first < starts.end).then_some(first..end);
            }
        }
        None
    }
}

// On a mismatch, reuse the longest suffix already known to be a prefix of
// the query. Each row is scanned in linear time, including repeated prefixes.
fn advance(chars: &[char], prefix: &[usize], mut matched: usize, next: char) -> usize {
    while matched > 0 && chars[matched] != next {
        matched = prefix[matched - 1];
    }
    matched + usize::from(chars[matched] == next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(hit: Option<SearchMatch>) -> Option<(usize, usize, usize)> {
        hit.map(|hit| (hit.row, hit.start_column, hit.end_column))
    }

    #[test]
    fn repeated_prefixes_keep_the_leftmost_match() {
        let mut terminal = Terminal::new(2, 20);
        terminal.feed_str("aaaaaaaab ababac");
        assert_eq!(
            bounds(SearchPattern::new("aaaab").find_next(&terminal, None)),
            Some((0, 4, 9))
        );
        assert_eq!(
            bounds(SearchPattern::new("abac").find_next(&terminal, None)),
            Some((0, 12, 16))
        );
        assert_eq!(
            SearchPattern::new("aaaaac").find_next(&terminal, None),
            None
        );
        assert_eq!(SearchPattern::new("").find_next(&terminal, None), None);
    }

    #[test]
    fn wide_glyphs_keep_grid_columns_and_skip_continuation_starts() {
        let mut terminal = Terminal::new(1, 12);
        terminal.feed_str("月🙂 月🙂");
        let pattern = SearchPattern::new("月🙂");
        assert_eq!(bounds(pattern.find_next(&terminal, None)), Some((0, 0, 4)));
        assert_eq!(
            bounds(pattern.find_next(&terminal, Some((0, 1)))),
            Some((0, 5, 9))
        );
        assert_eq!(
            bounds(pattern.find_next(&terminal, Some((0, 9)))),
            Some((0, 0, 4))
        );
    }

    #[test]
    fn unicode_search_matches_the_literal_grid_character() {
        let mut terminal = Terminal::new(1, 12);
        terminal.feed_str("É é E e");
        assert_eq!(
            bounds(SearchPattern::new("é").find_next(&terminal, None)),
            Some((0, 2, 3))
        );
        assert_eq!(
            SearchPattern::new("e\u{301}").find_next(&terminal, None),
            None
        );
    }

    #[test]
    fn next_starts_live_then_wraps_into_history() {
        let mut terminal = Terminal::new(2, 20);
        terminal.feed_str("old hit\r\nnew hit\r\nlast hit");
        let pattern = SearchPattern::new("hit");
        let first = pattern.find_next(&terminal, None).unwrap();
        assert_eq!(first.history_rows, 1);
        assert_eq!(bounds(Some(first)), Some((1, 4, 7)));
        assert_eq!(
            bounds(pattern.find_next(&terminal, Some((1, 7)))),
            Some((2, 5, 8))
        );
        assert_eq!(
            bounds(pattern.find_next(&terminal, Some((2, 8)))),
            Some((0, 4, 7))
        );

        terminal.feed_str("\x1b[?1049h");
        assert_eq!(pattern.find_next(&terminal, None), None);
        terminal.feed_str("hit");
        let found = pattern.find_next(&terminal, None).unwrap();
        assert_eq!(found.history_rows, 0);
        assert_eq!(bounds(Some(found)), Some((0, 0, 3)));
    }

    #[test]
    fn a_wrapped_match_can_extend_beyond_the_anchor_column() {
        let mut terminal = Terminal::new(1, 12);
        terminal.feed_str("xabc");
        let pattern = SearchPattern::new("abc");
        assert_eq!(
            bounds(pattern.find_next(&terminal, Some((0, 2)))),
            Some((0, 1, 4))
        );
    }
}
