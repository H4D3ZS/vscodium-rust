//! Turns a Warp block's raw PTY bytes into capped logical lines.

use crate::domain::terminal::{MAX_BLOCK_BYTES, MAX_BLOCK_LINES, MAX_BLOCK_LINE_BYTES};
use core_kit::{text::clip, CappedLines};
use std::time::{Duration, Instant};

/// Minimum spacing between live snapshots of one block.
pub(crate) const WARP_SNAPSHOT_INTERVAL: Duration = Duration::from_millis(33);

/// Turns a block's raw PTY bytes into capped logical lines.
///
/// A bare `\r` rewrites the current line as the bytes arrive: the content after
/// the last one wins. This turns a progress bar (`10%\r20%\r30%`) into its
/// final state and strips the `\r` of a CRLF, while leaving SGR colour escapes
/// untouched for `parse_ansi_line`.
#[doc(hidden)] // public only so the soak/perf tests can drive it headlessly
pub struct WarpOutput {
    /// An incomplete trailing UTF-8 sequence, at most three bytes between reads.
    tail: Vec<u8>,
    current: String,
    rewrite: bool,
    lines: CappedLines,
    dirty: bool,
    snapshot_at: Option<Instant>,
}

impl Default for WarpOutput {
    fn default() -> Self {
        Self {
            tail: Vec::new(),
            current: String::new(),
            rewrite: false,
            lines: CappedLines::new(MAX_BLOCK_LINES, MAX_BLOCK_BYTES, MAX_BLOCK_LINE_BYTES),
            dirty: false,
            snapshot_at: None,
        }
    }
}

impl WarpOutput {
    pub fn feed(&mut self, bytes: &[u8]) {
        if self.tail.is_empty() {
            self.push_bytes(bytes);
        } else {
            let mut data = std::mem::take(&mut self.tail);
            data.extend_from_slice(bytes);
            self.push_bytes(&data);
        }
        self.dirty = true;
    }

    fn push_bytes(&mut self, mut rest: &[u8]) {
        loop {
            let error = match std::str::from_utf8(rest) {
                Ok(text) => {
                    self.push_text(text);
                    break;
                }
                Err(error) => error,
            };
            let (valid, invalid) = rest.split_at(error.valid_up_to());
            self.push_text(&String::from_utf8_lossy(valid));
            let Some(bad) = error.error_len() else {
                // Incomplete: the rest of the sequence is in the next read.
                self.tail = invalid.to_vec();
                break;
            };
            self.push_text("\u{FFFD}");
            rest = &invalid[bad..];
        }
    }

    fn push_text(&mut self, text: &str) {
        for segment in text.split_inclusive(['\n', '\r']) {
            let (body, terminator) = match segment.as_bytes().last().copied() {
                Some(end @ (b'\n' | b'\r')) => (&segment[..segment.len() - 1], end),
                _ => (segment, 0),
            };
            if !body.is_empty() {
                if std::mem::take(&mut self.rewrite) {
                    self.current.clear();
                }
                self.push_run(body);
            }
            match terminator {
                b'\n' => self.end_line(),
                b'\r' => self.rewrite = true,
                _ => {}
            }
        }
    }

    fn push_run(&mut self, mut text: &str) {
        while text.len() > MAX_BLOCK_LINE_BYTES - self.current.len() {
            let prefix = clip(text, MAX_BLOCK_LINE_BYTES - self.current.len());
            self.current.push_str(prefix);
            self.end_line();
            text = &text[prefix.len()..];
        }
        self.current.push_str(text);
    }

    fn end_line(&mut self) {
        // Cloned, so each stored line is exactly sized and `current` keeps its
        // allocation.
        self.lines.push(self.current.clone());
        self.current.clear();
        self.rewrite = false;
    }

    /// The output so far, if it changed and the last snapshot is old enough.
    pub fn take_snapshot(&mut self, now: Instant) -> Option<Vec<String>> {
        let too_soon = self
            .snapshot_at
            .is_some_and(|at| now.duration_since(at) < WARP_SNAPSHOT_INTERVAL);
        if !self.dirty || too_soon {
            return None;
        }
        self.dirty = false;
        self.snapshot_at = Some(now);
        let mut snapshot: Vec<String> = self.lines.iter().cloned().collect();
        if !self.current.is_empty() {
            snapshot.push(self.current.clone());
        }
        Some(snapshot)
    }

    /// The complete output; leaves this empty and clean.
    pub fn finish(&mut self) -> Vec<String> {
        if !std::mem::take(&mut self.tail).is_empty() {
            self.push_text("\u{FFFD}");
        }
        if !self.current.is_empty() {
            self.end_line();
        }
        self.dirty = false;
        let empty = CappedLines::new(0, 0, 0);
        std::mem::replace(&mut self.lines, empty).into_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::terminal::{MAX_BLOCK_BYTES, MAX_BLOCK_LINE_BYTES};
    use std::time::Instant;

    #[test]
    fn invalid_utf8_does_not_stall_output() {
        let mut out = WarpOutput::default();
        out.feed(&[b'a', 0xFF, b'\n', b'b', b'\n']);
        assert!(out.tail.is_empty());
        assert_eq!(out.finish(), vec!["a\u{FFFD}", "b"]);
    }

    #[test]
    fn utf8_split_across_reads_is_reassembled() {
        let mut out = WarpOutput::default();
        let bytes = "é€\n".as_bytes();
        for b in bytes {
            out.feed(std::slice::from_ref(b));
        }
        assert_eq!(out.finish(), vec!["é€"]);
    }

    #[test]
    fn carriage_return_rewrites_and_crlf_are_collapsed() {
        let mut out = WarpOutput::default();
        out.feed(b"10%\r20%\r30%\r\ndone\r\n");
        assert_eq!(out.finish(), vec!["30%", "done"]);
    }

    #[test]
    fn newline_free_output_stays_bounded() {
        let mut out = WarpOutput::default();
        let chunk = [0u8; 8192];
        for _ in 0..1024 {
            out.feed(&chunk);
        }
        assert!(out.current.len() <= MAX_BLOCK_LINE_BYTES);
        let kept: usize = out.finish().iter().map(String::len).sum();
        assert!(kept <= MAX_BLOCK_BYTES, "kept {kept}");
    }

    #[test]
    fn multibyte_glyph_at_line_cap_and_crlf_survive_separate_reads() {
        let mut out = WarpOutput::default();
        let prefix = "a".repeat(MAX_BLOCK_LINE_BYTES - 1);
        out.feed(prefix.as_bytes());
        let glyph = "月".as_bytes();
        out.feed(&glyph[..1]);
        out.feed(&glyph[1..]);
        out.feed(b"\r");
        out.feed(b"\n");
        assert_eq!(out.finish(), [prefix, "月".into()]);
    }

    #[test]
    fn snapshots_are_coalesced_and_throttled() {
        let mut out = WarpOutput::default();
        let t0 = Instant::now();
        out.feed(b"one\n");
        out.feed(b"two\n");
        assert_eq!(out.take_snapshot(t0).unwrap(), vec!["one", "two"]);
        assert!(
            out.take_snapshot(t0 + WARP_SNAPSHOT_INTERVAL).is_none(),
            "unchanged"
        );
        out.feed(b"three");
        assert!(out.take_snapshot(t0).is_none(), "too soon");
        let later = out.take_snapshot(t0 + WARP_SNAPSHOT_INTERVAL).unwrap();
        assert_eq!(later, vec!["one", "two", "three"]);
        assert_eq!(out.finish().len(), 3);
        assert!(out.take_snapshot(t0 + WARP_SNAPSHOT_INTERVAL * 3).is_none());
    }
}
