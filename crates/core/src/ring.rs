//! Ring of text lines bounded by count, total bytes and per-line bytes.

use crate::text::clip;
use std::collections::VecDeque;

/// Default per-line cap for [`CappedLines::with_cap`]; tool output can arrive
/// as one enormous line.
const DEFAULT_LINE_BYTES: usize = 4 * 1024;

/// A ring of lines bounded by line count, total bytes and per-line bytes.
/// The oldest lines are evicted first; the newest line is always kept.
#[derive(Clone, Debug)]
pub struct CappedLines {
    lines: VecDeque<String>,
    bytes: usize,
    max_lines: usize,
    max_bytes: usize,
    max_line_bytes: usize,
}

impl CappedLines {
    pub fn new(max_lines: usize, max_bytes: usize, max_line_bytes: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            bytes: 0,
            max_lines,
            max_bytes,
            max_line_bytes,
        }
    }

    /// Bounded by line count only (bytes are implied by the per-line cap).
    pub fn with_cap(max_lines: usize) -> Self {
        let max_lines = max_lines.max(1);
        Self::new(
            max_lines,
            max_lines.saturating_mul(DEFAULT_LINE_BYTES),
            DEFAULT_LINE_BYTES,
        )
    }

    pub fn seeded<const N: usize>(max_lines: usize, lines: [String; N]) -> Self {
        let mut ring = Self::with_cap(max_lines);
        lines.into_iter().for_each(|line| ring.push(line));
        ring
    }

    pub fn push(&mut self, line: impl Into<String>) {
        let mut line = line.into();
        if line.len() > self.max_line_bytes {
            line = format!("{}…", clip(&line, self.max_line_bytes));
        }
        self.bytes += line.len();
        self.lines.push_back(line);
        while self.lines.len() > self.max_lines
            || (self.bytes > self.max_bytes && self.lines.len() > 1)
        {
            match self.lines.pop_front() {
                Some(old) => self.bytes -= old.len(),
                None => break,
            }
        }
    }

    /// Bytes currently held.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.bytes = 0;
    }

    /// The newest `n` lines, oldest first.
    pub fn tail(&self, n: usize) -> Vec<String> {
        let skip = self.lines.len().saturating_sub(n);
        self.lines.iter().skip(skip).cloned().collect()
    }

    pub fn into_vec(self) -> Vec<String> {
        self.lines.into()
    }
}

/// Read-only view as the underlying deque (`iter`, `len`, indexing, ...).
impl std::ops::Deref for CappedLines {
    type Target = VecDeque<String>;

    fn deref(&self) -> &Self::Target {
        &self.lines
    }
}

#[cfg(test)]
mod tests {
    use super::CappedLines;

    #[test]
    fn caps_by_line_count() {
        let mut ring = CappedLines::new(2, 1000, 100);
        for l in ["a", "b", "c"] {
            ring.push(l);
        }
        assert_eq!(ring.into_vec(), vec!["b", "c"]);
    }

    #[test]
    fn caps_by_bytes() {
        let mut ring = CappedLines::new(100, 8, 100);
        for l in ["aaaa", "bbbb", "cccc"] {
            ring.push(l);
        }
        assert_eq!(ring.bytes(), 8);
        assert_eq!(ring.into_vec(), vec!["bbbb", "cccc"]);
    }

    #[test]
    fn newest_line_survives_even_if_over_the_byte_cap() {
        let mut ring = CappedLines::new(10, 2, 100);
        ring.push("abcdef");
        assert_eq!(ring.into_vec(), vec!["abcdef"]);
    }

    #[test]
    fn long_multibyte_line_is_clipped_on_a_char_boundary() {
        let mut ring = CappedLines::new(10, 1000, 5);
        ring.push("ééééé");
        assert_eq!(ring.into_vec(), vec!["éé…"]);
    }

    #[test]
    fn byte_accounting_survives_clear_and_eviction() {
        let mut ring = CappedLines::new(2, 1000, 100);
        ring.push("ab");
        ring.push("cd");
        ring.push("ef");
        assert_eq!(ring.bytes(), 4);
        ring.clear();
        assert_eq!((ring.bytes(), ring.len()), (0, 0));
        assert!(ring.is_empty());
    }

    #[test]
    fn with_cap_and_tail_keep_the_newest() {
        let mut ring = CappedLines::with_cap(3);
        for i in 0..10 {
            ring.push(i.to_string());
        }
        assert_eq!(ring.len(), 3);
        assert_eq!(ring.tail(10), ["7", "8", "9"]);
        assert_eq!(ring.tail(2), ["8", "9"]);
        let seeded = CappedLines::seeded(1, ["x".to_string(), "y".to_string()]);
        assert_eq!(seeded.into_vec(), vec!["y"]);
    }
}
