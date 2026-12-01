//! YAML 1.2 core-schema typing of scalars and char-index -> byte-offset conversion.

use saphyr_parser::{ScalarStyle, Tag};
use schema_engine::ast::Kind;
use serde_json::Number;

/// Map a scalar to a node kind. Quoted and block scalars are always strings
/// unless an explicit `!!` tag says otherwise.
pub fn resolve(value: &str, style: ScalarStyle, tag: Option<&Tag>) -> Kind {
    let tag = tag.map(|t| t.suffix.as_str());
    let plain = matches!(style, ScalarStyle::Plain);
    match tag {
        Some("str") => return Kind::String(value.to_string()),
        Some("null") => return Kind::Null,
        Some("bool") => return plain_kind(value),
        Some("int" | "float") => return plain_kind(value),
        Some(_) => {}
        None if !plain => return Kind::String(value.to_string()),
        None => {}
    }
    if plain || tag.is_some() {
        plain_kind(value)
    } else {
        Kind::String(value.to_string())
    }
}

fn plain_kind(v: &str) -> Kind {
    match v {
        "" | "~" | "null" | "Null" | "NULL" => return Kind::Null,
        "true" | "True" | "TRUE" => return Kind::Bool(true),
        "false" | "False" | "FALSE" => return Kind::Bool(false),
        _ => {}
    }
    if let Some(n) = number(v) {
        return Kind::Number(n);
    }
    Kind::String(v.to_string())
}

fn number(v: &str) -> Option<Number> {
    let b = v.as_bytes();
    if b.is_empty() || !(b[0].is_ascii_digit() || matches!(b[0], b'-' | b'+' | b'.')) {
        return None;
    }
    if let Some(h) = v.strip_prefix("0x") {
        return i64::from_str_radix(h, 16).ok().map(Number::from);
    }
    if let Some(o) = v.strip_prefix("0o") {
        return i64::from_str_radix(o, 8).ok().map(Number::from);
    }
    let digits = v.trim_start_matches(['-', '+']);
    if !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()) {
        let s = v.strip_prefix('+').unwrap_or(v);
        return s.parse::<i64>().ok().map(Number::from).or_else(|| s.parse::<u64>().ok().map(Number::from)).or_else(|| s.parse::<f64>().ok().and_then(Number::from_f64));
    }
    let float_shape = digits.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'-' | b'+')) && digits.bytes().any(|c| c.is_ascii_digit());
    if float_shape && !digits.starts_with(['e', 'E']) {
        return v.parse::<f64>().ok().and_then(Number::from_f64);
    }
    None
}

/// Char index -> byte offset. Events arrive nearly in order, so a moving cursor is O(n) overall.
pub struct Conv<'a> {
    text: &'a str,
    ascii: bool,
    ci: usize,
    bi: usize,
}

impl<'a> Conv<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text, ascii: text.is_ascii(), ci: 0, bi: 0 }
    }

    pub fn byte(&mut self, char_idx: usize) -> usize {
        if self.ascii {
            return char_idx.min(self.text.len());
        }
        while self.ci < char_idx {
            match self.text[self.bi..].chars().next() {
                Some(c) => {
                    self.bi += c.len_utf8();
                    self.ci += 1;
                }
                None => break,
            }
        }
        while self.ci > char_idx {
            let c = self.text[..self.bi].chars().next_back().map_or(0, char::len_utf8);
            self.bi -= c;
            self.ci -= 1;
        }
        self.bi
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_schema_types() {
        let k = |s: &str| resolve(s, ScalarStyle::Plain, None);
        assert!(matches!(k("42"), Kind::Number(_)));
        assert!(matches!(k("-1.5e3"), Kind::Number(_)));
        assert!(matches!(k("0x1F"), Kind::Number(_)));
        assert!(matches!(k("true"), Kind::Bool(true)));
        assert!(matches!(k("~"), Kind::Null));
        assert!(matches!(k("yes"), Kind::String(_)));
        assert!(matches!(k("1.2.3"), Kind::String(_)));
        assert!(matches!(k("-"), Kind::String(_)));
        assert!(matches!(resolve("42", ScalarStyle::DoubleQuoted, None), Kind::String(_)));
    }

    #[test]
    fn conv_handles_multibyte_and_backwards() {
        let t = "aé日b";
        let mut c = Conv::new(t);
        assert_eq!(c.byte(3), 6);
        assert_eq!(c.byte(1), 1);
        assert_eq!(c.byte(4), t.len());
    }
}
