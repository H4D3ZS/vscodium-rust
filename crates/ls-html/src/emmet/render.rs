//! Rendering of expanded nodes with Emmet-style inline/block formatting.
use super::expand::{Node, NodeElem};
use super::snippets;
use super::Options;

pub fn render(nodes: &[Node], o: &Options) -> String {
    let mut r = Renderer { o, n: 0 };
    let mut s = r.list(nodes).join("\n");
    if o.snippet_stops {
        s.push_str("$0");
    }
    s
}

/// Inline nodes (text, inline tags with inline content) share their parent's line.
fn inline(n: &Node) -> bool {
    match n {
        Node::Text(_) => true,
        Node::Elem(e) => snippets::is_inline(&e.name) && e.children.iter().all(inline),
    }
}

struct Renderer<'a> {
    o: &'a Options,
    n: usize,
}

impl Renderer<'_> {
    fn stop(&mut self) -> String {
        if !self.o.snippet_stops {
            return String::new();
        }
        self.n += 1;
        format!("${{{}}}", self.n)
    }

    fn esc(&self, s: &str) -> String {
        if !self.o.snippet_stops {
            return s.to_string();
        }
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            if matches!(c, '\\' | '$' | '}') {
                out.push('\\');
            }
            out.push(c);
        }
        out
    }

    fn open(&mut self, e: &NodeElem) -> String {
        let mut s = format!("<{}", e.name);
        for a in &e.attrs {
            s.push(' ');
            s.push_str(&a.name);
            if let Some(v) = &a.value {
                s.push_str("=\"");
                if v.is_empty() {
                    s.push_str(&self.stop());
                } else {
                    s.push_str(&self.esc(&v.replace('"', "&quot;")));
                }
                s.push('"');
            }
        }
        let void = snippets::is_void(&e.name);
        s.push_str(if void && self.o.self_closing { " />" } else { ">" });
        s
    }

    fn list(&mut self, nodes: &[Node]) -> Vec<String> {
        if nodes.is_empty() {
            return Vec::new();
        }
        if nodes.iter().all(inline) {
            let mut line = String::new();
            for n in nodes {
                line.push_str(&self.node(n).concat());
            }
            return vec![line];
        }
        let mut out = Vec::new();
        for n in nodes {
            out.extend(self.node(n));
        }
        out
    }

    fn node(&mut self, n: &Node) -> Vec<String> {
        match n {
            Node::Text(t) => vec![self.esc(t)],
            Node::Elem(e) => self.elem(e),
        }
    }

    fn elem(&mut self, e: &NodeElem) -> Vec<String> {
        let open = self.open(e);
        if snippets::is_void(&e.name) {
            return vec![open];
        }
        let close = format!("</{}>", e.name);
        if e.children.is_empty() {
            let st = self.stop();
            if self.o.snippet_stops && e.name.eq_ignore_ascii_case("body") {
                return vec![open, format!("{}{}", self.o.indent, st), close];
            }
            return vec![format!("{open}{st}{close}")];
        }
        if e.children.iter().all(inline) {
            let body = self.list(&e.children).concat();
            return vec![format!("{open}{body}{close}")];
        }
        let mut out = vec![open];
        for l in self.list(&e.children) {
            out.push(format!("{}{}", self.o.indent, l));
        }
        out.push(close);
        out
    }
}
