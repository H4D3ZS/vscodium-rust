//! Token-based JSON / JSONC formatter. Keeps comments, never changes values.

#[derive(Debug, Clone, Copy)]
pub struct FormatOptions {
    pub tab_size: usize,
    pub insert_spaces: bool,
}

impl Default for FormatOptions {
    fn default() -> Self {
        Self { tab_size: 2, insert_spaces: true }
    }
}

#[derive(Debug, PartialEq)]
enum Tok<'a> {
    Punct(char),
    Text(&'a str),
    Line(&'a str),
    Block(&'a str),
}

struct Lexed<'a> {
    tok: Tok<'a>,
    nl_before: bool,
}

fn lex(text: &str) -> Vec<Lexed<'_>> {
    let b = text.as_bytes();
    let (mut i, mut out, mut nl) = (0, Vec::new(), false);
    while i < b.len() {
        let c = b[i];
        let start = i;
        let tok = match c {
            b'\n' | b'\r' => {
                nl = true;
                i += 1;
                continue;
            }
            c if c.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'{' | b'}' | b'[' | b']' | b',' | b':' => {
                i += 1;
                Tok::Punct(c as char)
            }
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' && b[i] != b'\n' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
                Tok::Text(&text[start..i])
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' && b[i] != b'\r' {
                    i += 1;
                }
                Tok::Line(text[start..i].trim_end())
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(b.len());
                Tok::Block(&text[start..i])
            }
            _ => {
                while i < b.len() && !b[i].is_ascii_whitespace() && !b",:{}[]\"".contains(&b[i]) {
                    i += 1;
                }
                if i == start {
                    i += 1;
                }
                Tok::Text(&text[start..i])
            }
        };
        out.push(Lexed { tok, nl_before: nl });
        nl = false;
    }
    out
}

/// Re-indent `text`. Returns the formatted document (with a trailing newline).
pub fn format(text: &str, opts: FormatOptions) -> String {
    let toks = lex(text);
    let unit = if opts.insert_spaces { " ".repeat(opts.tab_size.clamp(1, 16)) } else { "\t".to_string() };
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let (mut depth, mut pending_nl, mut line_open) = (0usize, false, false);
    let mut i = 0;
    let newline = |out: &mut String, depth: usize| {
        while out.ends_with(' ') {
            out.pop();
        }
        out.push('\n');
        out.push_str(&unit.repeat(depth));
    };
    while i < toks.len() {
        let t = &toks[i];
        let is_comment = matches!(t.tok, Tok::Line(_) | Tok::Block(_));
        pending_nl |= matches!(t.tok, Tok::Punct('}' | ']'));
        let same_line_comment = is_comment && !t.nl_before && !out.is_empty();
        if same_line_comment {
            out.push(' ');
        } else if pending_nl || (is_comment && t.nl_before && !out.is_empty()) {
            newline(&mut out, if matches!(t.tok, Tok::Punct('}' | ']')) { depth.saturating_sub(1) } else { depth });
            pending_nl = false;
        } else if !out.is_empty() && !matches!(t.tok, Tok::Punct(',' | ':')) && !line_open {
            out.push(' ');
        }
        line_open = false;
        match &t.tok {
            Tok::Punct(c @ ('{' | '[')) => {
                let close = if *c == '{' { '}' } else { ']' };
                out.push(*c);
                if matches!(toks.get(i + 1).map(|n| &n.tok), Some(Tok::Punct(x)) if *x == close) {
                    out.push(close);
                    i += 1;
                } else {
                    depth += 1;
                    pending_nl = true;
                }
            }
            Tok::Punct(c @ ('}' | ']')) => {
                depth = depth.saturating_sub(1);
                out.push(*c);
            }
            Tok::Punct(',') => {
                out.push(',');
                pending_nl = true;
            }
            Tok::Punct(':') => {
                out.push(':');
                line_open = false;
            }
            Tok::Punct(c) => out.push(*c),
            Tok::Text(s) | Tok::Block(s) => out.push_str(s),
            Tok::Line(s) => {
                out.push_str(s);
                pending_nl = true;
            }
        }
        i += 1;
    }
    while out.ends_with(' ') || out.ends_with('\n') {
        out.pop();
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indents_and_keeps_comments() {
        let src = "{\"a\":1,// note\n\"b\":[1,2,{}],\"c\":{\"d\":null}}";
        let out = format(src, FormatOptions::default());
        assert_eq!(out, "{\n  \"a\": 1, // note\n  \"b\": [\n    1,\n    2,\n    {}\n  ],\n  \"c\": {\n    \"d\": null\n  }\n}\n");
    }

    #[test]
    fn idempotent() {
        let once = format("{ \"a\" : [ 1 , 2 ] }", FormatOptions::default());
        assert_eq!(format(&once, FormatOptions::default()), once);
    }
}
