//! Byte-level helpers shared by the scanner: trivia, strings, interpolation.

use crate::scan::Lang;

pub struct Lexer<'a> {
    text: &'a str,
    bytes: &'a [u8],
    lang: Lang,
    pub pos: usize,
}

/// Skip whitespace and comments; returns the new position.
pub fn skip_trivia(lx: &mut Lexer) -> usize {
    let mut i = lx.pos;
    loop {
        match lx.bytes.get(i) {
            Some(b) if b.is_ascii_whitespace() => i += 1,
            Some(b'/') if lx.bytes.get(i + 1) == Some(&b'*') => i = lx.block_comment_end(i),
            Some(b'/') if lx.line_comments() && lx.bytes.get(i + 1) == Some(&b'/') => {
                i = lx.line_end(i);
            }
            _ => return i,
        }
    }
}

impl<'a> Lexer<'a> {
    pub fn new(text: &'a str, lang: Lang) -> Self {
        Self { text, bytes: text.as_bytes(), lang, pos: 0 }
    }

    pub fn text(&self) -> &'a str {
        self.text
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    pub fn slice(&self, s: usize, e: usize) -> &'a str {
        &self.text[s..e]
    }

    fn line_comments(&self) -> bool {
        self.lang != Lang::Css
    }

    fn block_comment_end(&self, i: usize) -> usize {
        match self.text[i + 2..].find("*/") {
            Some(p) => i + 2 + p + 2,
            None => self.bytes.len(),
        }
    }

    fn line_end(&self, i: usize) -> usize {
        self.bytes[i..].iter().position(|&b| b == b'\n').map_or(self.bytes.len(), |p| i + p)
    }

    fn string_end(&self, i: usize) -> usize {
        let q = self.bytes[i];
        let mut j = i + 1;
        while j < self.bytes.len() {
            match self.bytes[j] {
                b'\\' => j += 2,
                b if b == q => return j + 1,
                b'\n' => return j,
                _ => j += 1,
            }
        }
        self.bytes.len()
    }

    /// End of an `#{..}` / `@{..}` interpolation starting at the `{`.
    fn interp_end(&self, i: usize) -> usize {
        let mut d = 0usize;
        let mut j = i;
        while j < self.bytes.len() {
            match self.bytes[j] {
                b'{' => d += 1,
                b'}' => {
                    d -= 1;
                    if d == 0 {
                        return j + 1;
                    }
                }
                b'"' | b'\'' => j = self.string_end(j) - 1,
                _ => {}
            }
            j += 1;
        }
        self.bytes.len()
    }

    fn url_end(&self, i: usize) -> Option<usize> {
        // `i` points just after `url(`; unquoted urls are raw until `)`.
        let rest = &self.bytes[i..];
        let first = rest.iter().find(|b| !b.is_ascii_whitespace())?;
        if *first == b'"' || *first == b'\'' {
            return None;
        }
        rest.iter().position(|&b| b == b')' || b == b'\n').map(|p| i + p)
    }

    /// Skip one trivia/string/interpolation/url token at `i`, if any.
    fn skip_opaque(&self, i: usize) -> Option<usize> {
        let b = self.bytes[i];
        let nx = self.bytes.get(i + 1).copied();
        match b {
            b'/' if nx == Some(b'*') => Some(self.block_comment_end(i)),
            b'/' if nx == Some(b'/') && self.line_comments() && (i == 0 || self.bytes[i - 1] != b':') => {
                Some(self.line_end(i))
            }
            b'"' | b'\'' => Some(self.string_end(i)),
            b'#' | b'@' if nx == Some(b'{') => Some(self.interp_end(i + 1)),
            b'(' if i >= 3 && self.bytes[i - 3..i].eq_ignore_ascii_case(b"url") => self.url_end(i + 1),
            _ => None,
        }
    }

    /// Scan from `pos` to the end of a statement head. Returns the index of
    /// the terminator (`{`, `;`, `}`) or EOF.
    pub fn scan_head(&self) -> (usize, Option<u8>) {
        let mut i = self.pos;
        let mut depth = 0usize;
        while i < self.bytes.len() {
            if let Some(n) = self.skip_opaque(i) {
                i = n.max(i + 1);
                continue;
            }
            match self.bytes[i] {
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth = depth.saturating_sub(1),
                b'}' => return (i, Some(b'}')),
                b'{' | b';' if depth == 0 => return (i, Some(self.bytes[i])),
                _ => {}
            }
            i += 1;
        }
        (self.bytes.len(), None)
    }

    /// First `:` at nesting depth 0 within `[s, e)`.
    pub fn top_colon(&self, s: usize, e: usize) -> Option<usize> {
        let mut i = s;
        let mut depth = 0usize;
        while i < e {
            if let Some(n) = self.skip_opaque(i) {
                i = n.max(i + 1);
                continue;
            }
            match self.bytes[i] {
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth = depth.saturating_sub(1),
                b':' if depth == 0 => return Some(i),
                _ => {}
            }
            i += 1;
        }
        None
    }
}
