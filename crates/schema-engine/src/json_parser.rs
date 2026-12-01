//! Error-tolerant JSON / JSONC parser that keeps byte spans.
//!
//! Unlike a strict parser it recovers from missing values, commas and closers,
//! so completion and hover still work in half-typed documents.

use crate::ast::{Kind, Node, Prop};

pub const MAX_DEPTH: usize = 256;

#[derive(Debug, Clone, PartialEq)]
pub struct SyntaxError {
    pub start: usize,
    pub end: usize,
    pub message: String,
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub allow_comments: bool,
    pub allow_trailing_commas: bool,
}

impl Options {
    pub const JSON: Options = Options { allow_comments: false, allow_trailing_commas: false };
    pub const JSONC: Options = Options { allow_comments: true, allow_trailing_commas: true };
}

#[derive(Debug, Default)]
pub struct Parsed {
    pub root: Option<Node>,
    pub errors: Vec<SyntaxError>,
    /// Spans of `//` and `/* */` comments.
    pub comments: Vec<(usize, usize)>,
}

pub fn parse(text: &str, opts: Options) -> Parsed {
    let mut p = P { s: text.as_bytes(), text, i: 0, opts, out: Parsed::default(), depth: 0 };
    p.ws();
    let root = p.value();
    p.ws();
    if p.i < p.s.len() {
        p.err(p.i, p.s.len(), "End of file expected");
    }
    p.out.root = root;
    p.out
}

pub(crate) struct P<'a> {
    pub(crate) s: &'a [u8],
    pub(crate) text: &'a str,
    pub(crate) i: usize,
    pub(crate) opts: Options,
    pub(crate) out: Parsed,
    pub(crate) depth: usize,
}

impl P<'_> {
    pub(crate) fn err(&mut self, start: usize, end: usize, msg: &str) {
        if self.out.errors.len() < 200 {
            self.out.errors.push(SyntaxError { start, end: end.max(start), message: msg.to_string() });
        }
    }

    pub(crate) fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn ws(&mut self) {
        while let Some(c) = self.peek() {
            match c {
                b' ' | b'\t' | b'\n' | b'\r' => self.i += 1,
                b'/' if matches!(self.s.get(self.i + 1), Some(b'/' | b'*')) => self.comment(),
                0xEF if self.s[self.i..].starts_with(&[0xEF, 0xBB, 0xBF]) => self.i += 3,
                _ => break,
            }
        }
    }

    fn comment(&mut self) {
        let start = self.i;
        if self.s[self.i + 1] == b'/' {
            while self.peek().is_some_and(|c| c != b'\n' && c != b'\r') {
                self.i += 1;
            }
        } else {
            self.i += 2;
            loop {
                match self.peek() {
                    None => {
                        self.err(start, self.i, "Unterminated comment");
                        break;
                    }
                    Some(b'*') if self.s.get(self.i + 1) == Some(&b'/') => {
                        self.i += 2;
                        break;
                    }
                    _ => self.i += 1,
                }
            }
        }
        self.out.comments.push((start, self.i));
        if !self.opts.allow_comments {
            self.err(start, self.i, "Comments are not permitted in JSON.");
        }
    }

    pub(crate) fn value(&mut self) -> Option<Node> {
        let start = self.i;
        match self.peek()? {
            b'{' => self.nested(|p| p.object()),
            b'[' => self.nested(|p| p.array()),
            b'"' => {
                let s = self.string();
                Some(Node::new(Kind::String(s), start, self.i))
            }
            b'-' | b'0'..=b'9' => Some(self.number()),
            c if c.is_ascii_alphabetic() => self.literal(),
            b',' | b'}' | b']' | b':' => None,
            _ => {
                let w = self.text[self.i..].chars().next().map_or(1, char::len_utf8);
                self.i += w;
                self.err(start, self.i, "Unexpected character");
                None
            }
        }
    }

    fn nested(&mut self, f: impl FnOnce(&mut Self) -> Node) -> Option<Node> {
        if self.depth >= MAX_DEPTH {
            let at = self.i;
            self.err(at, at + 1, "Maximum nesting depth exceeded");
            self.i = self.s.len();
            return None;
        }
        self.depth += 1;
        let n = f(self);
        self.depth -= 1;
        Some(n)
    }

    fn array(&mut self) -> Node {
        let start = self.i;
        self.i += 1;
        let mut items = Vec::new();
        loop {
            self.ws();
            match self.peek() {
                None => {
                    self.err(self.i, self.i, "Expected comma or closing bracket");
                    break;
                }
                Some(b']') => {
                    self.i += 1;
                    break;
                }
                Some(b',') => {
                    self.err(self.i, self.i + 1, "Value expected");
                    self.i += 1;
                    continue;
                }
                Some(b'}' | b':') => {
                    self.err(self.i, self.i + 1, "Unexpected character in array");
                    self.i += 1;
                    continue;
                }
                _ => {}
            }
            let before = self.i;
            if let Some(v) = self.value() {
                items.push(v);
            }
            if !self.separator(b']', before, "Expected comma or closing bracket") {
                break;
            }
        }
        Node::new(Kind::Array(items), start, self.i)
    }

    /// Handle what follows an element. Returns false once the container closed.
    fn separator(&mut self, close: u8, before: usize, msg: &str) -> bool {
        self.ws();
        match self.peek() {
            Some(b',') => {
                let comma = self.i;
                self.i += 1;
                self.ws();
                if self.peek() == Some(close) {
                    if !self.opts.allow_trailing_commas {
                        self.err(comma, comma + 1, "Trailing comma");
                    }
                    self.i += 1;
                    return false;
                }
                true
            }
            Some(c) if c == close => {
                self.i += 1;
                false
            }
            None => {
                self.err(self.i, self.i, msg);
                false
            }
            _ => {
                if self.i == before {
                    self.i += 1;
                }
                self.err(self.i.saturating_sub(1), self.i, msg);
                true
            }
        }
    }

    fn object(&mut self) -> Node {
        let start = self.i;
        self.i += 1;
        let mut props = Vec::new();
        loop {
            self.ws();
            match self.peek() {
                None => {
                    self.err(self.i, self.i, "Expected comma or closing brace");
                    break;
                }
                Some(b'}') => {
                    self.i += 1;
                    break;
                }
                Some(b',') => {
                    self.err(self.i, self.i + 1, "Property expected");
                    self.i += 1;
                    continue;
                }
                Some(b']' | b':') => {
                    self.err(self.i, self.i + 1, "Unexpected character in object");
                    self.i += 1;
                    continue;
                }
                _ => {}
            }
            let before = self.i;
            props.push(self.property());
            if !self.separator(b'}', before, "Expected comma or closing brace") {
                break;
            }
        }
        Node::new(Kind::Object(props), start, self.i)
    }

    fn property(&mut self) -> Prop {
        let key_start = self.i;
        let key = if self.peek() == Some(b'"') {
            self.string()
        } else {
            while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'$') {
                self.i += 1;
            }
            self.err(key_start, self.i.max(key_start + 1), "Property keys must be doublequoted");
            self.text[key_start..self.i].to_string()
        };
        let key_end = self.i;
        self.ws();
        let mut value = None;
        if self.peek() == Some(b':') {
            self.i += 1;
            self.ws();
            value = self.value();
            if value.is_none() {
                self.err(self.i, self.i + 1, "Value expected");
            }
        } else {
            self.err(key_start, key_end, "Colon expected");
        }
        Prop { key, key_start, key_end, value }
    }
}
