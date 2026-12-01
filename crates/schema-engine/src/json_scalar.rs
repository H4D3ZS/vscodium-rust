//! Scalar tokens (literals, numbers, strings) for the tolerant JSON parser.

use crate::ast::{Kind, Node};
use crate::json_parser::P;
use serde_json::Number;

impl P<'_> {
    pub(crate) fn literal(&mut self) -> Option<Node> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_') {
            self.i += 1;
        }
        let kind = match &self.text[start..self.i] {
            "true" => Kind::Bool(true),
            "false" => Kind::Bool(false),
            "null" => Kind::Null,
            _ => {
                self.err(start, self.i, "Invalid literal");
                return None;
            }
        };
        Some(Node::new(kind, start, self.i))
    }

    pub(crate) fn number(&mut self) -> Node {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        let digits = |p: &mut Self| {
            let b = p.i;
            while p.peek().is_some_and(|c| c.is_ascii_digit()) {
                p.i += 1;
            }
            p.i > b
        };
        let mut ok = digits(self);
        if self.peek() == Some(b'.') {
            self.i += 1;
            ok &= digits(self);
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            ok &= digits(self);
        }
        let t = &self.text[start..self.i];
        let leading_zero = t.trim_start_matches('-').len() > 1
            && t.trim_start_matches('-').starts_with('0')
            && t.trim_start_matches('-').as_bytes()[1].is_ascii_digit();
        if !ok || leading_zero {
            self.err(start, self.i, "Invalid number format");
        }
        let num = t.parse::<Number>().ok().or_else(|| t.parse::<f64>().ok().and_then(Number::from_f64));
        Node::new(num.map_or(Kind::Null, Kind::Number), start, self.i)
    }

    pub(crate) fn string(&mut self) -> String {
        let start = self.i;
        self.i += 1;
        let mut out = String::new();
        loop {
            let run = self.i;
            while self.peek().is_some_and(|c| c != b'"' && c != b'\\' && c >= 0x20) {
                self.i += 1;
            }
            out.push_str(&self.text[run..self.i]);
            match self.peek() {
                Some(b'"') => {
                    self.i += 1;
                    return out;
                }
                Some(b'\\') => self.escape(&mut out),
                Some(c) if c < 0x20 && c != b'\n' && c != b'\r' => {
                    self.err(self.i, self.i + 1, "Invalid control character in string");
                    self.i += 1;
                }
                _ => {
                    self.err(start, self.i, "Unexpected end of string");
                    return out;
                }
            }
        }
    }

    pub(crate) fn escape(&mut self, out: &mut String) {
        let at = self.i;
        self.i += 1;
        let Some(c) = self.peek() else { return };
        self.i += 1;
        match c {
            b'"' => out.push('"'),
            b'\\' => out.push('\\'),
            b'/' => out.push('/'),
            b'b' => out.push('\u{8}'),
            b'f' => out.push('\u{c}'),
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'u' => match self.hex4() {
                Some(hi @ 0xD800..=0xDBFF) if self.s[self.i..].starts_with(b"\\u") => {
                    let save = self.i;
                    self.i += 2;
                    match self.hex4() {
                        Some(lo @ 0xDC00..=0xDFFF) => {
                            let cp = 0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00);
                            out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                        }
                        _ => {
                            self.i = save;
                            out.push('\u{FFFD}');
                        }
                    }
                }
                Some(cp) => out.push(char::from_u32(cp).unwrap_or('\u{FFFD}')),
                None => self.err(at, self.i, "Invalid unicode escape sequence"),
            },
            _ => self.err(at, self.i, "Invalid escape character in string"),
        }
    }

    pub(crate) fn hex4(&mut self) -> Option<u32> {
        let h = self.text.get(self.i..self.i + 4)?;
        let v = u32::from_str_radix(h, 16).ok()?;
        self.i += 4;
        Some(v)
    }
}
