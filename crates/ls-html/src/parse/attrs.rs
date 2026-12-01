//! Attribute parsing for start tags.

use super::{Element, Attr, P};

impl<'a> P<'a> {
    /// Parse attributes from `i`; returns the offset after the tag.
    pub(super) fn attributes(&mut self, el: &mut Element, mut i: usize) -> usize {
        let n = self.b.len();
        loop {
            while i < n && self.b[i].is_ascii_whitespace() {
                i += 1;
            }
            match self.b.get(i) {
                None => return n,
                Some(b'>') => {
                    el.tag_closed = true;
                    return i + 1;
                }
                Some(b'/') if self.b.get(i + 1) == Some(&b'>') => {
                    el.tag_closed = true;
                    el.self_closing = true;
                    return i + 2;
                }
                Some(b'/') => i += 1,
                Some(b'<') => return i,
                Some(_) => i = self.attribute(el, i),
            }
        }
    }

    fn attribute(&mut self, el: &mut Element, start: usize) -> usize {
        let n = self.b.len();
        let mut i = start;
        while i < n && !self.b[i].is_ascii_whitespace() && !matches!(self.b[i], b'=' | b'>' | b'<') && !(self.b[i] == b'/' && self.b.get(i + 1) == Some(&b'>')) {
            i += 1;
        }
        if i == start {
            return i + 1;
        }
        let mut attr = Attr { name: (start, i), value: None };
        let mut j = i;
        while j < n && self.b[j].is_ascii_whitespace() {
            j += 1;
        }
        if self.b.get(j) == Some(&b'=') {
            j += 1;
            while j < n && self.b[j].is_ascii_whitespace() {
                j += 1;
            }
            match self.b.get(j) {
                Some(&q) if q == b'"' || q == b'\'' => {
                    let e = self.src[j + 1..].find(q as char).map_or(n, |e| j + 1 + e);
                    attr.value = Some((j + 1, e));
                    i = (e + 1).min(n);
                }
                Some(_) => {
                    let vs = j;
                    while j < n && !self.b[j].is_ascii_whitespace() && self.b[j] != b'>' {
                        j += 1;
                    }
                    attr.value = Some((vs, j));
                    i = j;
                }
                None => i = n,
            }
        }
        el.attrs.push(attr);
        i
    }
}
