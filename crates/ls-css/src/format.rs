//! Basic formatter: brace-depth indentation, one declaration per line,
//! normalized spacing. Comments and strings are preserved verbatim.

use crate::scan::Lang;

pub struct Options {
    pub indent: String,
}

impl Options {
    pub fn new(tab_size: usize, spaces: bool) -> Options {
        Options { indent: if spaces { " ".repeat(tab_size.clamp(1, 16)) } else { "\t".into() } }
    }
}

struct Fmt<'a> {
    t: &'a [u8],
    src: &'a str,
    lang: Lang,
    opt: &'a Options,
    out: String,
    cur: String,
    depth: usize,
    paren: usize,
    nl: usize,
    first_in_block: bool,
}

pub fn format(text: &str, lang: Lang, opt: &Options) -> String {
    let mut f = Fmt {
        t: text.as_bytes(), src: text, lang, opt, out: String::new(), cur: String::new(),
        depth: 0, paren: 0, nl: 0, first_in_block: true,
    };
    f.run();
    while f.out.ends_with("\n\n") {
        f.out.pop();
    }
    f.out
}

impl<'a> Fmt<'a> {
    fn run(&mut self) {
        let mut i = 0;
        while i < self.t.len() {
            let b = self.t[i];
            i = match b {
                b'\n' => self.newline(i),
                b' ' | b'\t' | b'\r' => self.space(i),
                b'/' if self.t.get(i + 1) == Some(&b'*') => self.comment(i, self.block_end(i)),
                b'/' if self.is_line_comment(i) => self.comment(i, self.line_end(i)),
                b'"' | b'\'' => self.string(i),
                b'#' | b'@' if self.t.get(i + 1) == Some(&b'{') => self.interp(i),
                b'(' if self.is_url(i) => self.raw_url(i),
                b'(' | b'[' => self.push_paren(i, 1),
                b')' | b']' => self.push_paren(i, -1),
                b'{' if self.paren == 0 => self.open(i),
                b'}' if self.paren == 0 => self.close(i),
                b';' if self.paren == 0 => self.semi(i),
                b',' => self.comma(i),
                _ => self.copy_char(i),
            };
        }
        self.flush_decl(false);
    }

    fn block_end(&self, i: usize) -> usize {
        self.src[i + 2..].find("*/").map_or(self.t.len(), |p| i + p + 4)
    }

    fn line_end(&self, i: usize) -> usize {
        self.t[i..].iter().position(|&b| b == b'\n').map_or(self.t.len(), |p| i + p)
    }

    fn is_line_comment(&self, i: usize) -> bool {
        self.lang != Lang::Css && self.t.get(i + 1) == Some(&b'/') && (i == 0 || self.t[i - 1] != b':')
    }

    fn is_url(&self, i: usize) -> bool {
        i >= 3 && self.t[i - 3..i].eq_ignore_ascii_case(b"url")
            && !matches!(self.t[i + 1..].iter().find(|b| !b.is_ascii_whitespace()), Some(b'"' | b'\'') | None)
    }

    fn pad(&self) -> String {
        self.opt.indent.repeat(self.depth)
    }

    fn newline(&mut self, i: usize) -> usize {
        if self.cur.is_empty() {
            self.nl += 1;
        } else if !self.cur.ends_with(' ') {
            self.cur.push(' ');
        }
        i + 1
    }

    fn space(&mut self, i: usize) -> usize {
        if !self.cur.is_empty() && !self.cur.ends_with(' ') {
            self.cur.push(' ');
        }
        i + 1
    }

    fn copy_char(&mut self, i: usize) -> usize {
        let ch = self.src[i..].chars().next().unwrap_or(' ');
        self.cur.push(ch);
        i + ch.len_utf8()
    }

    fn push_paren(&mut self, i: usize, d: i32) -> usize {
        self.paren = if d > 0 { self.paren + 1 } else { self.paren.saturating_sub(1) };
        self.cur.push(self.t[i] as char);
        i + 1
    }

    fn comma(&mut self, i: usize) -> usize {
        self.cur.push(',');
        let mut j = i + 1;
        while j < self.t.len() && matches!(self.t[j], b' ' | b'\t' | b'\n' | b'\r') {
            j += 1;
        }
        if j < self.t.len() {
            self.cur.push(' ');
        }
        j
    }

    fn string(&mut self, i: usize) -> usize {
        let q = self.t[i];
        let mut j = i + 1;
        while j < self.t.len() && self.t[j] != q && self.t[j] != b'\n' {
            j += if self.t[j] == b'\\' { 2 } else { 1 };
        }
        let end = (j + 1).min(self.t.len());
        self.cur.push_str(&self.src[i..end]);
        end
    }

    fn interp(&mut self, i: usize) -> usize {
        let mut d = 0;
        let mut j = i + 1;
        while j < self.t.len() {
            match self.t[j] {
                b'{' => d += 1,
                b'}' => {
                    d -= 1;
                    if d == 0 {
                        j += 1;
                        break;
                    }
                }
                _ => {}
            }
            j += 1;
        }
        self.cur.push_str(&self.src[i..j.min(self.t.len())]);
        j
    }

    fn raw_url(&mut self, i: usize) -> usize {
        let end = self.t[i..].iter().position(|&b| b == b')').map_or(self.t.len(), |p| i + p + 1);
        self.cur.push_str(self.src[i..end].trim_end());
        end
    }
}

mod emit;
