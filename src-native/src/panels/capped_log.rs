//! Ring buffer for console panels fed by long-running background threads.

use std::collections::VecDeque;

/// Longest line kept; tool output can arrive as one enormous line.
const MAX_LINE_BYTES: usize = 4 * 1024;

/// Holds the newest `cap` lines. Reads go through `Deref` to the `VecDeque`.
pub struct CappedLog {
    lines: VecDeque<String>,
    cap: usize,
}

impl CappedLog {
    pub fn new(cap: usize) -> Self {
        Self { lines: VecDeque::new(), cap: cap.max(1) }
    }

    pub fn seeded<const N: usize>(cap: usize, lines: [String; N]) -> Self {
        let mut log = Self::new(cap);
        lines.into_iter().for_each(|line| log.push(line));
        log
    }

    pub fn push(&mut self, mut line: String) {
        if line.len() > MAX_LINE_BYTES {
            let mut end = MAX_LINE_BYTES;
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            line.truncate(end);
            line.push('…');
            line.shrink_to_fit();
        }
        while self.lines.len() >= self.cap {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    pub fn clear(&mut self) {
        self.lines.clear();
    }

    /// The newest `n` lines, oldest first.
    pub fn tail(&self, n: usize) -> Vec<String> {
        let skip = self.lines.len().saturating_sub(n);
        self.lines.iter().skip(skip).cloned().collect()
    }
}

impl std::ops::Deref for CappedLog {
    type Target = VecDeque<String>;

    fn deref(&self) -> &Self::Target {
        &self.lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_newest_lines() {
        let mut log = CappedLog::new(3);
        for i in 0..10 {
            log.push(i.to_string());
        }
        assert_eq!(log.len(), 3);
        assert_eq!(log.tail(10), ["7", "8", "9"]);
        assert_eq!(log.tail(2), ["8", "9"]);
    }

    #[test]
    fn truncates_a_huge_line_on_a_char_boundary() {
        let mut log = CappedLog::new(1);
        log.push("é".repeat(MAX_LINE_BYTES));
        let line = &log[0];
        assert!(line.len() <= MAX_LINE_BYTES + '…'.len_utf8());
        assert!(line.ends_with('…'));
    }
}
