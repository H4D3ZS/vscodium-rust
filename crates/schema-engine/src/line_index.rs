//! Byte offset <-> (line, UTF-16 column) conversion, the unit LSP clients use.

#[derive(Debug, Clone)]
pub struct LineIndex {
    starts: Vec<usize>,
    text_len: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pos {
    pub line: u32,
    pub character: u32,
}

impl LineIndex {
    pub fn new(text: &str) -> Self {
        let mut starts = vec![0];
        let b = text.as_bytes();
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'\n' => starts.push(i + 1),
                b'\r' if b.get(i + 1) != Some(&b'\n') => starts.push(i + 1),
                _ => {}
            }
            i += 1;
        }
        Self { starts, text_len: text.len() }
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.starts.get(line).copied().unwrap_or(self.text_len)
    }

    pub fn pos(&self, text: &str, offset: usize) -> Pos {
        let offset = offset.min(self.text_len);
        let line = self.starts.partition_point(|&s| s <= offset) - 1;
        let start = self.starts[line];
        let mut end = offset;
        while end > start && !text.is_char_boundary(end) {
            end -= 1;
        }
        let character = text[start..end].encode_utf16().count() as u32;
        Pos { line: line as u32, character }
    }

    pub fn offset(&self, text: &str, pos: Pos) -> usize {
        let line = pos.line as usize;
        if line >= self.starts.len() {
            return self.text_len;
        }
        let start = self.starts[line];
        let line_end = self.starts.get(line + 1).copied().unwrap_or(self.text_len);
        let mut units = 0u32;
        for (i, ch) in text[start..line_end].char_indices() {
            if units >= pos.character || ch == '\n' || ch == '\r' {
                return start + i;
            }
            units += ch.len_utf16() as u32;
        }
        line_end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_columns_round_trip() {
        let t = "ab\n\u{1F600}x\r\nz";
        let li = LineIndex::new(t);
        let off = t.find('x').unwrap();
        assert_eq!(li.pos(t, off), Pos { line: 1, character: 2 });
        assert_eq!(li.offset(t, Pos { line: 1, character: 2 }), off);
        assert_eq!(li.pos(t, t.len()).line, 2);
    }
}
