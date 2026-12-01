//! Bounded text buffers for logs and terminal output.

use std::collections::VecDeque;

/// Longest prefix of `s` that is at most `max` bytes and ends on a char boundary.
pub fn clip(s: &str, max: usize) -> &str {
    let mut end = max.min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// A ring of lines bounded by line count, total bytes and per-line bytes.
/// The oldest lines are evicted first.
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

    pub fn push(&mut self, line: impl Into<String>) {
        let mut line = line.into();
        if line.len() > self.max_line_bytes {
            line = format!("{}…", clip(&line, self.max_line_bytes));
        }
        self.bytes += line.len();
        self.lines.push_back(line);
        while self.lines.len() > self.max_lines || (self.bytes > self.max_bytes && self.lines.len() > 1) {
            if let Some(old) = self.lines.pop_front() {
                self.bytes -= old.len();
            }
        }
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &String> + ExactSizeIterator {
        self.lines.iter()
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.bytes = 0;
    }

    pub fn into_vec(self) -> Vec<String> {
        self.lines.into()
    }
}

#[cfg(test)]
mod tests {
    use super::{clip, CappedLines};

    #[test]
    fn evicts_oldest_by_line_count_and_bytes() {
        let mut by_count = CappedLines::new(2, 1000, 100);
        for l in ["a", "b", "c"] {
            by_count.push(l);
        }
        assert_eq!(by_count.into_vec(), vec!["b", "c"]);

        let mut by_bytes = CappedLines::new(100, 8, 100);
        for l in ["aaaa", "bbbb", "cccc"] {
            by_bytes.push(l);
        }
        assert_eq!(by_bytes.into_vec(), vec!["bbbb", "cccc"]);
    }

    #[test]
    fn long_multibyte_line_is_clipped_on_a_char_boundary() {
        assert_eq!(clip("héllo", 2), "h");
        let mut lines = CappedLines::new(10, 1000, 5);
        lines.push("ééééé");
        assert_eq!(lines.into_vec(), vec!["éé…"]);
    }
}
