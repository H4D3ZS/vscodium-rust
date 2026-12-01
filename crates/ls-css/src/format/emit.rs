//! Statement emission for the formatter.

use super::Fmt;

impl<'a> Fmt<'a> {
    fn blank_line_before(&mut self) {
        if self.nl >= 2 && !self.first_in_block && !self.out.is_empty() && !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
    }

    pub(super) fn open(&mut self, i: usize) -> usize {
        let head = normalize_head(self.cur.trim(), &self.pad());
        self.cur.clear();
        self.blank_line_before();
        let pad = self.pad();
        self.out.push_str(&pad);
        self.out.push_str(&head);
        self.out.push_str(if head.is_empty() { "{\n" } else { " {\n" });
        self.depth += 1;
        self.first_in_block = true;
        self.nl = 0;
        i + 1
    }

    pub(super) fn close(&mut self, i: usize) -> usize {
        self.flush_decl(false);
        self.depth = self.depth.saturating_sub(1);
        let pad = self.pad();
        self.out.push_str(&pad);
        self.out.push_str("}\n");
        self.first_in_block = false;
        self.nl = 0;
        i + 1
    }

    pub(super) fn semi(&mut self, i: usize) -> usize {
        self.flush_decl(true);
        i + 1
    }

    pub(super) fn flush_decl(&mut self, semi: bool) {
        let text = normalize_decl(self.cur.trim());
        self.cur.clear();
        if text.is_empty() {
            return;
        }
        self.blank_line_before();
        let pad = self.pad();
        self.out.push_str(&pad);
        self.out.push_str(&text);
        if semi {
            self.out.push(';');
        }
        self.out.push('\n');
        self.nl = 0;
        self.first_in_block = false;
    }

    pub(super) fn comment(&mut self, i: usize, end: usize) -> usize {
        let text = self.src[i..end].trim_end();
        if !self.cur.is_empty() {
            self.cur.push_str(text);
            self.cur.push(' ');
            return end;
        }
        if self.nl == 0 && self.out.ends_with('\n') && !self.out.ends_with("\n\n") {
            self.out.pop();
            self.out.push(' ');
            self.out.push_str(text);
            self.out.push('\n');
        } else {
            self.blank_line_before();
            let pad = self.pad();
            self.out.push_str(&pad);
            self.out.push_str(text);
            self.out.push('\n');
        }
        self.nl = 0;
        self.first_in_block = false;
        end
    }
}

fn normalize_decl(s: &str) -> String {
    let mut depth = 0i32;
    let mut quote = 0u8;
    for (i, &b) in s.as_bytes().iter().enumerate() {
        if quote != 0 {
            if b == quote {
                quote = 0;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => quote = b,
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b':' if depth == 0 => {
                let (name, value) = (s[..i].trim(), s[i + 1..].trim());
                if name.is_empty() || name.contains(' ') && !name.starts_with('$') {
                    return s.to_string();
                }
                return if value.is_empty() { format!("{name}:") } else { format!("{name}: {value}") };
            }
            _ => {}
        }
    }
    s.to_string()
}

fn normalize_head(s: &str, pad: &str) -> String {
    if s.starts_with('@') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    let mut depth = 0i32;
    let mut quote = 0u8;
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
        } else {
            match c {
                b'"' | b'\'' => quote = c,
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                b',' if depth == 0 => {
                    out.push_str(",\n");
                    out.push_str(pad);
                    i = skip_spaces(b, i + 1);
                    continue;
                }
                b'>' | b'+' | b'~' if depth == 0 && b.get(i + 1) != Some(&b'=') => {
                    while out.ends_with(' ') {
                        out.pop();
                    }
                    let at_start = out.rsplit('\n').next().is_none_or(|l| l.trim().is_empty());
                    if !at_start {
                        out.push(' ');
                    }
                    out.push(c as char);
                    out.push(' ');
                    i = skip_spaces(b, i + 1);
                    continue;
                }
                _ => {}
            }
        }
        let ch = s[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out.trim_end().to_string()
}

fn skip_spaces(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i] == b' ' {
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_and_decl() {
        assert_eq!(normalize_head("a>b,c", ""), "a > b,\nc");
        assert_eq!(normalize_head("a:not(.x+.y)", ""), "a:not(.x+.y)");
        assert_eq!(normalize_decl("color :red"), "color: red");
        assert_eq!(normalize_decl("background:url(a:b)"), "background: url(a:b)");
    }
}
