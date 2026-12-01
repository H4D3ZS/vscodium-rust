//! Text positions: byte offsets <-> LSP (line, UTF-16 column).

use serde_json::{json, Value};

/// Line start table for one document.
pub struct LineIndex {
    starts: Vec<usize>,
    len: usize,
}

impl LineIndex {
    pub fn new(text: &str) -> Self {
        let mut starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        Self { starts, len: text.len() }
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// Byte offset to (line, utf16 column).
    pub fn position(&self, text: &str, off: usize) -> (u32, u32) {
        let off = off.min(self.len);
        let line = self.starts.partition_point(|&s| s <= off) - 1;
        let start = self.starts[line];
        let mut end = off;
        while end > start && !text.is_char_boundary(end) {
            end -= 1;
        }
        let col: usize = text[start..end].chars().map(char::len_utf16).sum();
        (line as u32, col as u32)
    }

    /// (line, utf16 column) to byte offset, clamped to the line.
    pub fn offset(&self, text: &str, line: u32, col: u32) -> usize {
        let line = line as usize;
        if line >= self.starts.len() {
            return self.len;
        }
        let start = self.starts[line];
        let end = self.starts.get(line + 1).copied().unwrap_or(self.len);
        let mut units = 0u32;
        for (i, c) in text[start..end].char_indices() {
            if units >= col || c == '\n' {
                return start + i;
            }
            units += c.len_utf16() as u32;
        }
        end
    }

    pub fn range(&self, text: &str, s: usize, e: usize) -> Value {
        let (sl, sc) = self.position(text, s);
        let (el, ec) = self.position(text, e);
        json!({"start": {"line": sl, "character": sc}, "end": {"line": el, "character": ec}})
    }

    pub fn line_of(&self, off: usize) -> usize {
        self.starts.partition_point(|&s| s <= off) - 1
    }
}

/// True for bytes allowed in CSS identifiers (ASCII subset plus non-ASCII).
pub fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b >= 0x80
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_utf16() {
        let t = "a\u{1F600}b\nxy";
        let li = LineIndex::new(t);
        let off = t.find('b').unwrap();
        assert_eq!(li.position(t, off), (0, 3));
        assert_eq!(li.offset(t, 0, 3), off);
        assert_eq!(li.position(t, t.len()), (1, 2));
        assert_eq!(li.offset(t, 9, 0), t.len());
    }
}
