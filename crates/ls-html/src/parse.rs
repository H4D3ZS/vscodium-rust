//! Tolerant HTML parser that keeps byte spans. Never fails.
//!
//! html5ever is deliberately not used: it normalizes the tree and drops
//! source positions, which an editor needs for ranges and linked editing.

pub type Span = (usize, usize);

pub struct Attr {
    pub name: Span,
    /// Value text without quotes.
    pub value: Option<Span>,
}

pub struct EndTag {
    /// Offset of `<` in `</name>`.
    pub start: usize,
    pub name: Span,
    pub end: usize,
}

pub struct Element {
    pub name: String,
    pub name_span: Span,
    pub start: usize,
    pub start_tag_end: usize,
    pub end: usize,
    pub tag_closed: bool,
    pub self_closing: bool,
    pub attrs: Vec<Attr>,
    pub end_tag: Option<EndTag>,
    /// Raw text content for script/style/textarea/title.
    pub raw: Option<Span>,
    pub children: Vec<Element>,
}

pub struct ParseError {
    pub span: Span,
    pub message: String,
}

pub struct Parsed {
    pub roots: Vec<Element>,
    pub comments: Vec<Span>,
    pub errors: Vec<ParseError>,
}

pub const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr",
];
const RAW: &[&str] = &["script", "style", "textarea", "title"];
const MAX_NODES: usize = 400_000;
const MAX_DEPTH: usize = 512;
const BLOCK_CLOSES_P: &[&str] = &[
    "address", "article", "aside", "blockquote", "details", "div", "dl", "fieldset", "figcaption", "figure",
    "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hgroup", "hr", "main", "menu", "nav", "ol",
    "p", "pre", "section", "table", "ul",
];

pub fn is_void(name: &str) -> bool {
    VOID.contains(&name)
}

fn closes(open: &str, new: &str) -> bool {
    match open {
        "p" => BLOCK_CLOSES_P.contains(&new),
        "li" => new == "li",
        "dt" | "dd" => matches!(new, "dt" | "dd"),
        "option" => matches!(new, "option" | "optgroup"),
        "optgroup" => new == "optgroup",
        "rt" | "rp" => matches!(new, "rt" | "rp"),
        "tr" => matches!(new, "tr" | "tbody" | "tfoot" | "thead"),
        "td" | "th" => matches!(new, "td" | "th" | "tr" | "tbody" | "tfoot" | "thead"),
        "thead" | "tbody" | "tfoot" => matches!(new, "tbody" | "tfoot" | "thead"),
        "caption" | "colgroup" => matches!(new, "thead" | "tbody" | "tfoot" | "tr"),
        "head" => new == "body",
        _ => false,
    }
}

mod attrs;

struct P<'a> {
    src: &'a str,
    b: &'a [u8],
    stack: Vec<Element>,
    out: Parsed,
    count: usize,
}

pub fn parse(src: &str) -> Parsed {
    let mut p = P {
        src,
        b: src.as_bytes(),
        stack: Vec::new(),
        out: Parsed { roots: Vec::new(), comments: Vec::new(), errors: Vec::new() },
        count: 0,
    };
    p.run();
    p.out
}

fn name_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b':' | b'.' | b'_') || c >= 0x80
}

impl<'a> P<'a> {
    fn run(&mut self) {
        let mut i = 0;
        while let Some(rel) = self.src[i..].find('<') {
            let p = i + rel;
            let next = self.b.get(p + 1).copied().unwrap_or(0);
            i = if self.src[p..].starts_with("<!--") {
                let end = self.src[p + 4..].find("-->").map_or(self.b.len(), |e| p + 4 + e + 3);
                self.out.comments.push((p, end));
                end
            } else if next == b'!' || next == b'?' {
                self.src[p..].find('>').map_or(self.b.len(), |e| p + e + 1)
            } else if next == b'/' {
                self.end_tag(p)
            } else if next.is_ascii_alphabetic() && self.count < MAX_NODES {
                self.start_tag(p)
            } else {
                p + 1
            };
        }
        while !self.stack.is_empty() {
            self.pop_one(self.b.len());
        }
    }

    fn attach(&mut self, el: Element) {
        match self.stack.last_mut() {
            Some(parent) => parent.children.push(el),
            None => self.out.roots.push(el),
        }
    }

    fn pop_one(&mut self, end: usize) {
        if let Some(mut el) = self.stack.pop() {
            el.end = end.max(el.start_tag_end);
            self.attach(el);
        }
    }

    fn end_tag(&mut self, p: usize) -> usize {
        let ns = p + 2;
        let mut ne = ns;
        while ne < self.b.len() && name_byte(self.b[ne]) {
            ne += 1;
        }
        let close = self.src[ne..].find('>').map_or(self.b.len(), |e| ne + e + 1);
        let name = self.src[ns..ne].to_ascii_lowercase();
        let Some(idx) = self.stack.iter().rposition(|e| e.name == name) else {
            let msg = format!("Unexpected closing tag </{}>", &self.src[ns..ne]);
            self.out.errors.push(ParseError { span: (p, close), message: msg });
            return close;
        };
        while self.stack.len() > idx + 1 {
            self.pop_one(p);
        }
        if let Some(el) = self.stack.last_mut() {
            el.end_tag = Some(EndTag { start: p, name: (ns, ne), end: close });
            el.end = close;
        }
        if let Some(el) = self.stack.pop() {
            self.attach(el);
        }
        close
    }

    fn start_tag(&mut self, p: usize) -> usize {
        let ns = p + 1;
        let mut ne = ns;
        while ne < self.b.len() && name_byte(self.b[ne]) {
            ne += 1;
        }
        let name = self.src[ns..ne].to_ascii_lowercase();
        let mut el = Element {
            name, name_span: (ns, ne), start: p, start_tag_end: ne, end: ne, tag_closed: false,
            self_closing: false, attrs: Vec::new(), end_tag: None, raw: None, children: Vec::new(),
        };
        let after = self.attributes(&mut el, ne);
        el.start_tag_end = after;
        el.end = after;
        if !el.tag_closed {
            self.out.errors.push(ParseError { span: (p, ne), message: format!("Unterminated tag <{}", &self.src[ns..ne]) });
        }
        while self.stack.last().is_some_and(|top| closes(&top.name, &el.name)) {
            self.pop_one(p);
        }
        self.count += 1;
        self.place(el, after)
    }

    fn place(&mut self, mut el: Element, after: usize) -> usize {
        if is_void(&el.name) || el.self_closing || !el.tag_closed || self.stack.len() >= MAX_DEPTH {
            self.attach(el);
            return after;
        }
        if RAW.contains(&el.name.as_str()) {
            return self.raw_element(el, after);
        }
        el.end = after;
        self.stack.push(el);
        after
    }

    fn raw_element(&mut self, mut el: Element, after: usize) -> usize {
        let Some(cs) = self.find_raw_close(&el.name, after) else {
            el.raw = Some((after, self.b.len()));
            el.end = self.b.len();
            self.attach(el);
            return self.b.len();
        };
        let ns = cs + 2;
        let ne = ns + el.name.len();
        let close = self.src[ne..].find('>').map_or(self.b.len(), |e| ne + e + 1);
        el.raw = Some((after, cs));
        el.end_tag = Some(EndTag { start: cs, name: (ns, ne), end: close });
        el.end = close;
        self.attach(el);
        close
    }

    /// Offset of the `</name` closing a raw-text element, ASCII case-insensitive.
    fn find_raw_close(&self, name: &str, from: usize) -> Option<usize> {
        let mut pos = from;
        while let Some(rel) = self.src[pos..].find("</") {
            let p = pos + rel;
            let end = p + 2 + name.len();
            let hit = self.b.get(p + 2..end).is_some_and(|s| s.eq_ignore_ascii_case(name.as_bytes()))
                && !self.b.get(end).is_some_and(|&c| name_byte(c));
            if hit {
                return Some(p);
            }
            pos = p + 2;
        }
        None
    }
}

impl Parsed {
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Element, usize)) {
        fn go<'a>(els: &'a [Element], d: usize, f: &mut dyn FnMut(&'a Element, usize)) {
            for e in els {
                f(e, d);
                go(&e.children, d + 1, f);
            }
        }
        go(&self.roots, 0, f);
    }
}
