//! Tolerant structure scanner for CSS / SCSS / Less.
//!
//! Never fails: broken input yields a best-effort tree with byte spans, which
//! is what completion, symbols and folding need while the user is typing.
//! Strict syntax errors come from `raffia` (see `diag`).

use crate::lex::{skip_trivia, Lexer};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Css,
    Scss,
    Less,
}

impl Lang {
    pub fn from_id(id: &str) -> Lang {
        match id {
            "scss" | "sass" => Lang::Scss,
            "less" => Lang::Less,
            _ => Lang::Css,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Rule,
    AtRule,
    Decl,
    /// SCSS `$x: ..` or Less `@x: ..`.
    Var,
}

pub type Span = (usize, usize);

#[derive(Debug, Clone)]
pub struct Node {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
    /// Selector, at-rule `@name`, property or variable name.
    pub head: Span,
    /// Declaration value or at-rule prelude.
    pub value: Span,
    /// Inside the braces (open+1, close or EOF).
    pub body: Option<Span>,
    pub closed: bool,
    pub children: Vec<Node>,
}

pub struct Sheet {
    pub nodes: Vec<Node>,
    pub truncated: bool,
}

const MAX_NODES: usize = 400_000;
const MAX_DEPTH: usize = 96;

pub fn scan(text: &str, lang: Lang) -> Sheet {
    let mut s = Scanner { lx: Lexer::new(text, lang), count: 0, truncated: false };
    let nodes = s.block(0, true);
    Sheet { nodes, truncated: s.truncated }
}

struct Scanner<'a> {
    lx: Lexer<'a>,
    count: usize,
    truncated: bool,
}

impl<'a> Scanner<'a> {
    fn block(&mut self, depth: usize, top: bool) -> Vec<Node> {
        let mut out = Vec::new();
        loop {
            self.lx.pos = skip_trivia(&mut self.lx);
            let Some(b) = self.lx.peek() else { break };
            if b == b'}' {
                if top {
                    self.lx.pos += 1;
                    continue;
                }
                break;
            }
            if b == b';' {
                self.lx.pos += 1;
                continue;
            }
            if self.count >= MAX_NODES {
                self.truncated = true;
                self.lx.pos = self.lx.len();
                break;
            }
            if let Some(n) = self.statement(depth) {
                self.count += 1;
                out.push(n);
            }
        }
        out
    }

    fn statement(&mut self, depth: usize) -> Option<Node> {
        let start = self.lx.pos;
        let (end_head, term) = self.lx.scan_head();
        let head_text = self.lx.slice(start, end_head);
        let tr = trim(self.lx.text(), start, end_head);
        if term == Some(b'{') {
            let at = head_text.starts_with('@') && !is_less_var(head_text);
            return Some(self.braced(start, tr, end_head, at, depth));
        }
        if term == Some(b';') {
            self.lx.pos = end_head + 1;
        } else {
            self.lx.pos = end_head;
        }
        let stop = if term == Some(b';') { end_head + 1 } else { end_head };
        if tr.0 >= tr.1 {
            return None;
        }
        Some(self.simple(start, tr, stop, term == Some(b';')))
    }

    fn braced(&mut self, start: usize, head: Span, open: usize, at: bool, depth: usize) -> Node {
        self.lx.pos = open + 1;
        let children = if depth >= MAX_DEPTH {
            self.skip_balanced();
            Vec::new()
        } else {
            self.block(depth + 1, false)
        };
        let close = self.lx.pos;
        let closed = self.lx.peek() == Some(b'}');
        if closed {
            self.lx.pos += 1;
        }
        let mut node = Node {
            kind: if at { Kind::AtRule } else { Kind::Rule },
            start,
            end: self.lx.pos,
            head,
            value: (head.1, head.1),
            body: Some((open + 1, close)),
            closed,
            children,
        };
        if at {
            split_at_rule(self.lx.text(), &mut node);
        }
        node
    }

    fn skip_balanced(&mut self) {
        let mut d = 1usize;
        while let Some(b) = self.lx.peek() {
            match b {
                b'{' => d += 1,
                b'}' => {
                    d -= 1;
                    if d == 0 {
                        return;
                    }
                }
                _ => {}
            }
            self.lx.pos += 1;
        }
    }

    fn simple(&mut self, start: usize, tr: Span, stop: usize, semi: bool) -> Node {
        let text = self.lx.text();
        let src = &text[tr.0..tr.1];
        let colon = self.lx.top_colon(tr.0, tr.1);
        let mut node = Node {
            kind: Kind::Decl,
            start,
            end: stop,
            head: tr,
            value: (tr.1, tr.1),
            body: None,
            closed: semi,
            children: Vec::new(),
        };
        if src.starts_with('@') {
            node.kind = if is_less_var(src) { Kind::Var } else { Kind::AtRule };
            if node.kind == Kind::AtRule {
                split_at_rule(text, &mut node);
                return node;
            }
        }
        match colon {
            Some(c) => {
                node.head = trim(text, tr.0, c);
                node.value = trim(text, c + 1, tr.1);
                if src.starts_with('$') {
                    node.kind = if node.kind == Kind::Decl { Kind::Var } else { node.kind };
                }
            }
            None => node.value = (tr.1, tr.1),
        }
        node
    }
}

/// Less variable: `@name :` (not `@media (..)`).
fn is_less_var(head: &str) -> bool {
    let b = head.as_bytes();
    let mut i = 1;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'-' || b[i] == b'_') {
        i += 1;
    }
    i > 1 && head[i..].trim_start().starts_with(':')
}

/// Split `@name prelude` into head = `@name`, value = prelude.
fn split_at_rule(text: &str, n: &mut Node) {
    let full = n.head;
    let b = text.as_bytes();
    let mut i = full.0 + 1;
    while i < full.1 && (b[i].is_ascii_alphanumeric() || b[i] == b'-' || b[i] == b'_') {
        i += 1;
    }
    n.head = (full.0, i);
    n.value = trim(text, i, full.1);
}

pub fn trim(text: &str, s: usize, e: usize) -> Span {
    let b = text.as_bytes();
    let (mut s, mut e) = (s, e.min(b.len()));
    while s < e && b[s].is_ascii_whitespace() {
        s += 1;
    }
    while e > s && b[e - 1].is_ascii_whitespace() {
        e -= 1;
    }
    (s, e)
}

impl Sheet {
    /// Visit every node depth-first.
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Node, usize)) {
        fn go<'a>(ns: &'a [Node], d: usize, f: &mut dyn FnMut(&'a Node, usize)) {
            for n in ns {
                f(n, d);
                go(&n.children, d + 1, f);
            }
        }
        go(&self.nodes, 0, f);
    }

    /// Chain of nodes whose body contains `off`, outermost first.
    pub fn body_path(&self, off: usize) -> Vec<&Node> {
        let mut path = Vec::new();
        let mut level = &self.nodes;
        loop {
            let hit = level.iter().find(|n| matches!(n.body, Some((s, e)) if off >= s && off <= e && (n.closed || off <= e)));
            match hit {
                Some(n) => {
                    path.push(n);
                    level = &n.children;
                }
                None => return path,
            }
        }
    }
}
