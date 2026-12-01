//! The terminal's hot path: PTY bytes in, scrollback out.
//!
//! This replaces a reader loop that had three real problems, all of them on the
//! path every byte of output takes:
//!
//! 1. **A mutex lock and a `String` clone per character.** The current line was
//!    republished with `*shared = line.clone()` for *every printable char*, so
//!    a build printing 10k chars/second did 10k locks and 10k allocations a
//!    second. Now a chunk is decoded, applied, and published once.
//! 2. **UTF-8 split across reads.** Each 4 KiB chunk went through
//!    `String::from_utf8_lossy` independently, so a multi-byte character
//!    landing on a chunk boundary became `�`. Any non-ASCII output — a path
//!    with an accent, a model's em dash, box-drawing in a progress bar —
//!    corrupted at random. Incomplete trailing bytes are now carried to the
//!    next chunk.
//! 3. **Unbounded `pending`.** Raw output accumulated for the UI to drain, with
//!    no cap, so a long-running command in a panel nobody was looking at grew
//!    it until the process died.
//!
//! Keeping it here, in the engine crate, is also what makes the line discipline
//! testable: it used to live inside the reader thread's closure, where none of
//! these cases could be exercised.

/// Scrollback cap, in lines.
pub const MAX_LINES: usize = 5_000;

/// How many lines to drop when the cap is hit.
///
/// Dropping a block rather than one line per push keeps this amortised — a
/// `Vec::drain(0..1)` per line is a memcpy of the whole buffer per line of
/// output.
const TRIM_BLOCK: usize = 500;

/// Cap on undrained raw output.
///
/// The UI drains this each frame while a terminal is visible; when it is not,
/// nothing drains it. Without a cap, `cargo build` in a hidden panel grows it
/// without limit. 256 KiB is far more than a frame's worth and still bounded.
pub const MAX_PENDING_BYTES: usize = 256 * 1024;

/// Longest single line kept before it is forced to wrap.
///
/// A program emitting megabytes without a newline (a binary accidentally
/// `cat`ed) would otherwise build one enormous `String`, and every character
/// after that would be an O(n) push into it.
pub const MAX_LINE_LEN: usize = 8 * 1024;

/// Line discipline and scrollback for one terminal.
#[derive(Debug)]
pub struct TerminalStream {
    lines: Vec<String>,
    current: String,
    /// Bytes of a multi-byte character that arrived at the end of a chunk.
    /// At most three, since that is the longest incomplete UTF-8 prefix.
    partial: Vec<u8>,
    /// Raw text the UI has not drained yet.
    pending: String,
    /// True once `pending` had to be truncated, so the UI can say output was
    /// dropped rather than silently showing a gap.
    pending_overflowed: bool,
    /// A bare carriage return was the last thing seen, so the next printable
    /// character starts the line again (how progress bars redraw).
    pending_cr: bool,
}

impl Default for TerminalStream {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalStream {
    pub fn new() -> Self {
        Self {
            lines: Vec::new(),
            current: String::new(),
            partial: Vec::new(),
            pending: String::new(),
            pending_overflowed: false,
            pending_cr: false,
        }
    }

    /// Completed lines, oldest first.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// The line being typed or printed, without a trailing newline yet.
    pub fn current_line(&self) -> &str {
        &self.current
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.current.is_empty()
    }

    /// Take the raw text accumulated since the last call.
    pub fn take_pending(&mut self) -> String {
        self.pending_overflowed = false;
        std::mem::take(&mut self.pending)
    }

    /// Whether output was dropped because nothing drained it in time.
    pub fn pending_overflowed(&self) -> bool {
        self.pending_overflowed
    }

    /// Wipe the screen, as `Ctrl+L` does.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.current.clear();
        self.pending.clear();
        self.pending_cr = false;
    }

    /// Feed one chunk of PTY output.
    ///
    /// Safe to call with chunk boundaries anywhere, including inside a
    /// multi-byte character or between a `\r` and its `\n`.
    pub fn feed(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }

        // Stitch any carried bytes onto the front, then decode as far as
        // possible and carry whatever trails.
        let decoded = if self.partial.is_empty() {
            self.decode_carrying(bytes)
        } else {
            let mut joined = std::mem::take(&mut self.partial);
            joined.extend_from_slice(bytes);
            self.decode_carrying(&joined)
        };

        // Raw passthrough for anything rendering the stream itself, bounded.
        if self.pending.len() + decoded.len() > MAX_PENDING_BYTES {
            let keep = MAX_PENDING_BYTES / 2;
            if self.pending.len() > keep {
                // On a char boundary, or this panics on non-ASCII output.
                let cut = self
                    .pending
                    .char_indices()
                    .nth(self.pending.chars().count().saturating_sub(keep))
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                self.pending.drain(..cut);
            }
            self.pending_overflowed = true;
        }
        self.pending.push_str(&decoded);

        for c in decoded.chars() {
            self.push_char(c);
        }
    }

    /// Decode `bytes` as UTF-8, keeping an incomplete trailing sequence for the
    /// next chunk. Invalid bytes still become `�` — that is a real decoding
    /// error, not a chunk boundary.
    fn decode_carrying(&mut self, bytes: &[u8]) -> String {
        match std::str::from_utf8(bytes) {
            Ok(s) => s.to_string(),
            Err(e) => {
                let good = e.valid_up_to();
                let decoded = String::from_utf8_lossy(&bytes[..good]).into_owned();
                match e.error_len() {
                    // Genuinely invalid: decode the rest lossily so the stream
                    // keeps moving rather than stalling on a bad byte.
                    Some(_) => {
                        let mut out = decoded;
                        out.push_str(&String::from_utf8_lossy(&bytes[good..]));
                        out
                    }
                    // Incomplete tail — the rest of the character is in the
                    // next chunk.
                    None => {
                        let tail = &bytes[good..];
                        // A sequence can be at most 4 bytes, so a longer tail
                        // is corruption rather than a split character.
                        if tail.len() < 4 {
                            self.partial.extend_from_slice(tail);
                        } else {
                            let mut out = decoded;
                            out.push_str(&String::from_utf8_lossy(tail));
                            return out;
                        }
                        decoded
                    }
                }
            }
        }
    }

    fn push_line(&mut self) {
        let line = std::mem::take(&mut self.current);
        self.lines.push(line);
        if self.lines.len() > MAX_LINES {
            self.lines.drain(0..TRIM_BLOCK);
        }
    }

    fn push_char(&mut self, c: char) {
        match c {
            '\r' => {
                // Not acted on yet: `\r\n` is a newline, a lone `\r` is a
                // rewrite. Which one it is depends on the next character,
                // which may be in the next chunk.
                self.pending_cr = true;
            }
            '\n' => {
                self.pending_cr = false;
                self.push_line();
            }
            '\x08' => {
                self.pending_cr = false;
                self.current.pop();
            }
            '\x0c' => {
                // Ctrl+L
                self.pending_cr = false;
                self.clear();
            }
            // Other C0 control bytes are not text. Tab is kept because it is
            // layout the renderer should see.
            c if (c as u32) < 0x20 && c != '\t' => {
                self.pending_cr = false;
            }
            c => {
                if self.pending_cr {
                    // Progress-bar redraw: the line starts over.
                    self.current.clear();
                    self.pending_cr = false;
                }
                if self.current.len() >= MAX_LINE_LEN {
                    // Force a wrap rather than growing one line without bound.
                    self.push_line();
                }
                self.current.push(c);
            }
        }
    }

    /// Scrollback plus the line in progress — what the renderer draws.
    pub fn visible_lines(&self) -> Vec<&str> {
        let mut out: Vec<&str> = self.lines.iter().map(String::as_str).collect();
        if !self.current.is_empty() {
            out.push(&self.current);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fed(chunks: &[&[u8]]) -> TerminalStream {
        let mut s = TerminalStream::new();
        for c in chunks {
            s.feed(c);
        }
        s
    }

    #[test]
    fn splits_output_into_lines() {
        let s = fed(&[b"one\ntwo\nthree"]);
        assert_eq!(s.lines(), ["one", "two"]);
        assert_eq!(s.current_line(), "three");
        assert_eq!(s.visible_lines(), ["one", "two", "three"]);
    }

    #[test]
    fn crlf_is_one_newline_even_across_a_chunk_boundary() {
        // The split that produced a phantom blank line: `\r` ended one read and
        // `\n` began the next.
        let s = fed(&[b"one\r", b"\ntwo\r\n"]);
        assert_eq!(s.lines(), ["one", "two"]);
        assert_eq!(s.current_line(), "");
    }

    #[test]
    fn a_bare_carriage_return_rewrites_the_line() {
        // How every progress bar works.
        let s = fed(&[b"50%\r100%"]);
        assert_eq!(s.current_line(), "100%");
        assert!(s.lines().is_empty(), "no line was finished");

        // And across a chunk boundary.
        let s = fed(&[b"50%\r", b"100%"]);
        assert_eq!(s.current_line(), "100%");
    }

    #[test]
    fn a_multibyte_character_split_across_reads_survives() {
        // The corruption bug: `é` is 0xC3 0xA9, and a 4 KiB read can end
        // between them. Each chunk decoded alone gave `�`.
        let s = fed(&[&[b'c', b'a', b'f', 0xC3], &[0xA9, b'\n']]);
        assert_eq!(s.lines(), ["café"]);

        // A 4-byte emoji split at every possible point.
        let emoji = "🚀".as_bytes();
        for cut in 1..emoji.len() {
            let s = fed(&[&emoji[..cut], &emoji[cut..]]);
            assert_eq!(s.current_line(), "🚀", "split at {cut}");
        }

        // And one byte at a time, the worst case.
        let mut s = TerminalStream::new();
        for b in "héllo wörld".as_bytes() {
            s.feed(&[*b]);
        }
        assert_eq!(s.current_line(), "héllo wörld");
    }

    #[test]
    fn genuinely_invalid_bytes_do_not_stall_the_stream() {
        // A bad byte must become a replacement character and let output keep
        // flowing, not be carried forever as a maybe-incomplete sequence.
        let s = fed(&[&[b'a', 0xFF, b'b', b'\n']]);
        assert_eq!(s.lines().len(), 1);
        let line = &s.lines()[0];
        assert!(line.starts_with('a') && line.ends_with('b'), "{line:?}");
        assert!(line.contains('\u{FFFD}'), "{line:?}");
    }

    #[test]
    fn an_overlong_incomplete_tail_is_not_carried_forever() {
        // Four or more trailing bytes cannot be one split character, so they
        // are corruption; carrying them would wedge the decoder.
        let s = fed(&[&[0xF0, 0x9F, 0x9A, 0xF0, 0x9F]]);
        assert!(!s.current_line().is_empty(), "something was emitted");
    }

    #[test]
    fn backspace_erases_and_formfeed_clears() {
        let s = fed(&[b"abc\x08\x08x"]);
        assert_eq!(s.current_line(), "ax");

        let s = fed(&[b"old\nlines\n\x0cfresh"]);
        assert!(s.lines().is_empty(), "form feed wiped the scrollback");
        assert_eq!(s.current_line(), "fresh");
    }

    #[test]
    fn backspace_on_an_empty_line_is_harmless() {
        let s = fed(&[b"\x08\x08\x08"]);
        assert_eq!(s.current_line(), "");
        assert!(s.is_empty());
    }

    #[test]
    fn tabs_are_kept_and_other_control_bytes_are_not() {
        // A tab is layout the renderer needs; a bell or a vertical tab is not
        // text and would render as a box.
        let s = fed(&[b"a\tb\x07c\x0bd\x00e\n"]);
        assert_eq!(s.lines(), ["a\tbcde"]);
    }

    #[test]
    fn scrollback_is_capped_and_trimmed_in_blocks() {
        let mut s = TerminalStream::new();
        for i in 0..(MAX_LINES + TRIM_BLOCK + 10) {
            s.feed(format!("line {i}\n").as_bytes());
        }
        assert!(s.lines().len() <= MAX_LINES, "{}", s.lines().len());
        // The newest survived; the oldest did not.
        assert!(s.lines().last().unwrap().contains(&format!(
            "line {}",
            MAX_LINES + TRIM_BLOCK + 9
        )));
        assert!(!s.lines().iter().any(|l| l == "line 0"));
    }

    #[test]
    fn one_enormous_line_is_wrapped_rather_than_grown_without_bound() {
        // A binary accidentally `cat`ed emits megabytes with no newline.
        let mut s = TerminalStream::new();
        s.feed(&vec![b'x'; MAX_LINE_LEN * 2 + 5]);
        assert!(s.current_line().len() <= MAX_LINE_LEN);
        assert_eq!(s.lines().len(), 2, "wrapped into whole lines");
        assert!(s.lines().iter().all(|l| l.len() == MAX_LINE_LEN));
    }

    #[test]
    fn pending_is_drained_and_bounded() {
        let mut s = TerminalStream::new();
        s.feed(b"hello\n");
        assert_eq!(s.take_pending(), "hello\n");
        assert_eq!(s.take_pending(), "", "draining twice yields nothing");
        assert!(!s.pending_overflowed());

        // Nothing drains it while the panel is hidden.
        for _ in 0..200 {
            s.feed(&vec![b'z'; 4096]);
        }
        assert!(
            s.pending.len() <= MAX_PENDING_BYTES,
            "pending grew to {}",
            s.pending.len()
        );
        assert!(s.pending_overflowed(), "the UI should be told output was dropped");
        s.take_pending();
        assert!(!s.pending_overflowed(), "the flag resets on drain");
    }

    #[test]
    fn truncating_pending_never_splits_a_character() {
        // Dropping bytes mid-character used to panic on a non-ASCII stream.
        let mut s = TerminalStream::new();
        let chunk = "héllo wörld 🚀 ".repeat(64);
        for _ in 0..400 {
            s.feed(chunk.as_bytes());
        }
        let got = s.take_pending();
        assert!(got.len() <= MAX_PENDING_BYTES + chunk.len());
        // Valid UTF-8 by construction, which is the real assertion here.
        assert!(got.chars().count() > 0);
    }

    #[test]
    fn an_empty_feed_does_nothing() {
        let mut s = TerminalStream::new();
        s.feed(b"");
        assert!(s.is_empty());
        assert_eq!(s.take_pending(), "");
    }

    #[test]
    fn clearing_resets_everything_including_a_held_carriage_return() {
        let mut s = TerminalStream::new();
        s.feed(b"progress 50%\r");
        s.clear();
        s.feed(b"after");
        // Without clearing `pending_cr`, "after" would have wiped itself.
        assert_eq!(s.current_line(), "after");
        assert!(s.lines().is_empty());
    }
}
