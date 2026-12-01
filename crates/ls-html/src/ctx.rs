//! Cursor context inside or outside a tag, found by scanning back from the cursor.

use crate::parse::Span;

#[derive(Debug, PartialEq, Eq)]
pub enum Ctx {
    Text,
    /// `<na|`: name starts at `.0`.
    TagName { start: usize },
    /// `</na|`
    EndTagName { start: usize },
    /// Between or on attribute names of `tag`.
    AttrName { tag: String, start: usize },
    /// Inside a value; `start` is the first byte of the value text (after any quote).
    AttrValue { tag: String, attr: String, start: usize, quoted: bool },
}

/// Names of attributes already written in the tag text before the cursor.
pub fn existing_attrs(text: &str, lt: usize, off: usize) -> Vec<String> {
    let mut out = Vec::new();
    let tag = &text[lt..off];
    let mut i = tag.find(char::is_whitespace).unwrap_or(tag.len());
    let b = tag.as_bytes();
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let s = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' && b[i] != b'/' {
            i += 1;
        }
        if i > s {
            out.push(tag[s..i].to_ascii_lowercase());
        }
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b.get(i) == Some(&b'=') {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            match b.get(i) {
                Some(&q) if q == b'"' || q == b'\'' => {
                    i = tag[i + 1..].find(q as char).map_or(b.len(), |p| i + 2 + p);
                }
                _ => {
                    while i < b.len() && !b[i].is_ascii_whitespace() {
                        i += 1;
                    }
                }
            }
        }
    }
    out
}

/// Offset of the `<` of the tag containing `off`, if the cursor is inside one.
pub fn tag_start(text: &str, off: usize) -> Option<usize> {
    let lt = text[..off].rfind('<')?;
    let b = text.as_bytes();
    let mut quote = 0u8;
    for &c in &b[lt..off] {
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
        } else if c == b'"' || c == b'\'' {
            quote = c;
        } else if c == b'>' {
            return None;
        }
    }
    let next = b.get(lt + 1).copied().unwrap_or(0);
    (next == b'/' || next.is_ascii_alphabetic() || lt + 1 == off).then_some(lt)
}

pub fn context(text: &str, off: usize) -> Ctx {
    let Some(lt) = tag_start(text, off) else { return Ctx::Text };
    let b = text.as_bytes();
    if b.get(lt + 1) == Some(&b'/') {
        return Ctx::EndTagName { start: lt + 2 };
    }
    let inner = &text[lt + 1..off];
    let Some(name_end) = inner.find(char::is_whitespace) else { return Ctx::TagName { start: lt + 1 } };
    let tag = inner[..name_end].to_ascii_lowercase();
    attr_context(text, lt, off, tag)
}

fn attr_context(text: &str, lt: usize, off: usize, tag: String) -> Ctx {
    let before = &text[lt..off];
    let b = before.as_bytes();
    // Last '=' outside quotes decides whether we are in a value.
    let mut quote = 0u8;
    let mut eq: Option<usize> = None;
    let mut value_start: Option<Span> = None;
    for (i, &c) in b.iter().enumerate() {
        if quote != 0 {
            if c == quote {
                quote = 0;
                value_start = None;
            }
            continue;
        }
        match c {
            b'=' => eq = Some(i),
            b'"' | b'\'' if eq.is_some() => {
                quote = c;
                value_start = Some((i + 1, i + 1));
            }
            c if c.is_ascii_whitespace() && value_start.is_none() => {
                if let Some(e) = eq {
                    if before[e + 1..i].trim().is_empty() {
                        continue;
                    }
                    eq = None;
                }
            }
            _ => {}
        }
    }
    let start_of_word = |from: usize| {
        let mut s = off;
        while s > from && !b[s - lt - 1].is_ascii_whitespace() && b[s - lt - 1] != b'=' {
            s -= 1;
        }
        s
    };
    if let (Some(e), true) = (eq, quote != 0) {
        let attr = attr_before(before, e);
        return Ctx::AttrValue { tag, attr, start: lt + value_start.map_or(e + 1, |v| v.0), quoted: true };
    }
    if let Some(e) = eq {
        let attr = attr_before(before, e);
        let mut s = lt + e + 1;
        while s < off && b[s - lt].is_ascii_whitespace() {
            s += 1;
        }
        return Ctx::AttrValue { tag, attr, start: s, quoted: false };
    }
    Ctx::AttrName { tag, start: start_of_word(lt) }
}

fn attr_before(before: &str, eq: usize) -> String {
    let head = before[..eq].trim_end();
    let s = head.rfind(|c: char| c.is_whitespace()).map_or(0, |p| p + 1);
    head[s..].to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Ctx {
        let off = s.find('|').unwrap();
        let t = s.replace('|', "");
        context(&t, off)
    }

    #[test]
    fn contexts() {
        assert_eq!(at("<di|"), Ctx::TagName { start: 1 });
        assert_eq!(at("<div></|"), Ctx::EndTagName { start: 7 });
        assert_eq!(at("<div></div>|"), Ctx::Text);
        assert!(matches!(at("<a hr|"), Ctx::AttrName { ref tag, start: 3 } if tag == "a"));
        assert!(matches!(at("<a href=|"), Ctx::AttrValue { ref attr, quoted: false, .. } if attr == "href"));
        assert!(matches!(at("<a target=\"_b|"), Ctx::AttrValue { ref attr, quoted: true, start: 11, .. } if attr == "target"));
        assert!(matches!(at("<a href=\"x\" |"), Ctx::AttrName { .. }));
        assert_eq!(existing_attrs("<a href=\"x y\" id=z ", 0, 19), vec!["href", "id"]);
    }
}
