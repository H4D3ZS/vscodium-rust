//! Lexical helpers of the abbreviation parser (names, numbers, attributes, text).
use super::parse::{push_attr, Attr, Parser, MAX_REPEAT};

impl Parser {
    pub(crate) fn name(&mut self) -> String {
        let mut n = String::new();
        match self.peek() {
            Some('!') => {
                self.pos += 1;
                return "!".to_string();
            }
            Some(c) if c.is_alphabetic() || c == '_' => {}
            _ => return n,
        }
        while let Some(c) = self.peek() {
            if c.is_alphanumeric() || "-_:$@".contains(c) {
                n.push(c);
                self.pos += 1;
            } else {
                break;
            }
        }
        n
    }

    pub(crate) fn ident(&mut self) -> Result<String, String> {
        let mut n = String::new();
        while let Some(c) = self.peek() {
            if c.is_alphanumeric() || "-_$@:".contains(c) {
                n.push(c);
                self.pos += 1;
            } else {
                break;
            }
        }
        if n.is_empty() {
            return self.err("expected a name");
        }
        Ok(n)
    }

    pub(crate) fn number(&mut self) -> Result<usize, String> {
        let mut d = String::new();
        while let Some(c) = self.peek().filter(|c| c.is_ascii_digit()) {
            if d.len() >= 6 {
                return self.err("repeat count too large");
            }
            d.push(c);
            self.pos += 1;
        }
        match d.parse::<usize>() {
            Ok(n) if (1..=MAX_REPEAT).contains(&n) => Ok(n),
            Ok(_) => self.err(&format!("repeat count must be 1..={MAX_REPEAT}")),
            Err(_) => self.err("expected a repeat count"),
        }
    }

    /// Parse `name=value` pairs after `[` up to and including `]`.
    pub(crate) fn attrs(&mut self, out: &mut Vec<Attr>) -> Result<(), String> {
        loop {
            while self.peek().is_some_and(char::is_whitespace) {
                self.pos += 1;
            }
            match self.peek() {
                None => return self.err("missing ']'"),
                Some(']') => {
                    self.pos += 1;
                    return Ok(());
                }
                _ => {}
            }
            let mut name = String::new();
            while let Some(c) = self.peek() {
                if c.is_whitespace() || c == '=' || c == ']' {
                    break;
                }
                name.push(c);
                self.pos += 1;
            }
            if name.is_empty() {
                return self.err("bad attribute");
            }
            if self.peek() == Some('=') {
                self.pos += 1;
                let v = self.attr_value()?;
                push_attr(out, &name, Some(v));
            } else if let Some(n) = name.strip_suffix('.') {
                push_attr(out, n, None);
            } else {
                push_attr(out, &name, Some(String::new()));
            }
        }
    }

    pub(crate) fn attr_value(&mut self) -> Result<String, String> {
        let mut v = String::new();
        if let Some(q @ ('"' | '\'')) = self.peek() {
            self.pos += 1;
            while let Some(c) = self.peek() {
                self.pos += 1;
                if c == q {
                    return Ok(v);
                }
                v.push(c);
            }
            return self.err("unterminated quote");
        }
        while let Some(c) = self.peek() {
            if c.is_whitespace() || c == ']' {
                break;
            }
            v.push(c);
            self.pos += 1;
        }
        Ok(v)
    }

    /// Parse `{text}` body (after the opening brace); braces nest, `\` escapes.
    pub(crate) fn text(&mut self) -> Result<String, String> {
        let (mut depth, mut t) = (0usize, String::new());
        while let Some(c) = self.peek() {
            self.pos += 1;
            match c {
                '\\' => {
                    if let Some(n) = self.peek() {
                        if n == '$' {
                            t.push('\\');
                        }
                        t.push(n);
                        self.pos += 1;
                    }
                }
                '{' => {
                    depth += 1;
                    t.push(c);
                }
                '}' if depth == 0 => return Ok(t),
                '}' => {
                    depth -= 1;
                    t.push(c);
                }
                _ => t.push(c),
            }
        }
        self.err("missing '}'")
    }
}
