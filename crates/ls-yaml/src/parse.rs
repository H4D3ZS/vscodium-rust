//! saphyr event stream -> position-carrying tree (multi-document, anchors, aliases, merge keys).

use crate::scalar::{resolve, Conv};
use saphyr_parser::{Event, Parser, ScalarStyle, Span};
use schema_engine::ast::{count_nodes, Kind, Node, Prop};
use schema_engine::json_parser::SyntaxError;
use schema_engine::lsp::Parsed;
use std::collections::HashMap;

/// Total nodes (including alias expansions) one file may produce.
pub const MAX_NODES: usize = 1_000_000;
pub const MAX_DEPTH: usize = 256;

struct Frame {
    is_map: bool,
    start: usize,
    anchor: usize,
    props: Vec<Prop>,
    items: Vec<Node>,
    key: Option<(String, usize, usize)>,
}

struct Builder<'a> {
    text: &'a str,
    conv: Conv<'a>,
    stack: Vec<Frame>,
    anchors: HashMap<usize, Node>,
    roots: Vec<Node>,
    doc: Option<Node>,
    nodes: usize,
    parsed: Parsed,
}

pub fn parse(text: &str) -> Parsed {
    let mut b = Builder { text, conv: Conv::new(text), stack: Vec::new(), anchors: HashMap::new(), roots: Vec::new(), doc: None, nodes: 0, parsed: Parsed::default() };
    let mut parser = Parser::new_from_str(text);
    while let Some(ev) = parser.next_event() {
        match ev {
            Ok((e, span)) => {
                if !b.event(e, span) {
                    break;
                }
            }
            Err(err) => {
                let at = b.conv.byte(err.marker().index());
                let end = text[at.min(text.len())..].find('\n').map_or(text.len(), |i| at + i).max(at + 1).min(text.len().max(at));
                b.parsed.errors.push(SyntaxError { start: at, end, message: err.info().to_string() });
                break;
            }
        }
    }
    b.finish()
}

fn retarget(n: &mut Node, s: usize, e: usize) {
    n.start = s;
    n.end = e;
    match &mut n.kind {
        Kind::Array(items) => items.iter_mut().for_each(|c| retarget(c, s, e)),
        Kind::Object(props) => props.iter_mut().for_each(|p| {
            p.key_start = s;
            p.key_end = e;
            if let Some(v) = &mut p.value {
                retarget(v, s, e);
            }
        }),
        _ => {}
    }
}

impl Builder<'_> {
    fn event(&mut self, e: Event, span: Span) -> bool {
        let (s, en) = (self.conv.byte(span.start.index()), self.conv.byte(span.end.index()));
        match e {
            Event::Scalar(v, style, aid, tag) => {
                if matches!(style, ScalarStyle::Literal | ScalarStyle::Folded) {
                    self.parsed.protected.push((s, en));
                }
                let kind = resolve(&v, style, tag.as_deref());
                let mut n = Node::new(kind, s, en);
                if matches!(n.kind, Kind::Null) && v.is_empty() {
                    n.end = n.start;
                }
                if aid > 0 {
                    self.anchors.insert(aid, n.clone());
                }
                self.attach(n, Some(v.to_string()));
            }
            Event::Alias(id) => {
                let mut n = self.anchors.get(&id).cloned().unwrap_or_else(|| Node::new(Kind::Null, s, en));
                self.nodes += count_nodes(&n);
                if self.nodes > MAX_NODES {
                    self.parsed.errors.push(SyntaxError { start: s, end: en, message: "Too many aliased nodes".into() });
                    return false;
                }
                retarget(&mut n, s, en);
                let key = match &n.kind {
                    Kind::String(t) => Some(t.clone()),
                    other => Some(Node::new(other.clone(), 0, 0).to_value().to_string()),
                };
                self.attach(n, key);
            }
            Event::MappingStart(aid, _) | Event::SequenceStart(aid, _) => {
                if self.stack.len() >= MAX_DEPTH {
                    self.parsed.errors.push(SyntaxError { start: s, end: en.max(s + 1), message: "Maximum nesting depth exceeded".into() });
                    return false;
                }
                let is_map = matches!(e, Event::MappingStart(..));
                self.stack.push(Frame { is_map, start: s, anchor: aid, props: Vec::new(), items: Vec::new(), key: None });
            }
            Event::MappingEnd | Event::SequenceEnd => self.close(en),
            Event::DocumentStart(_) => self.anchors.clear(),
            Event::DocumentEnd => self.end_doc(),
            _ => {}
        }
        self.nodes += 1;
        self.nodes <= MAX_NODES
    }

    fn close(&mut self, end: usize) {
        let Some(f) = self.stack.pop() else { return };
        let last = f.props.iter().filter_map(|p| p.value.as_ref().map(|v| v.end.max(p.key_end))).max().or_else(|| f.items.last().map(|i| i.end));
        let flow = matches!(self.text.as_bytes().get(f.start), Some(b'[' | b'{'));
        let end = if flow { end.max(last.unwrap_or(0)) } else { last.map_or(end, |l| l.max(f.start)) }.max(f.start);
        let kind = if f.is_map { Kind::Object(merge_keys(f.props)) } else { Kind::Array(f.items) };
        let n = Node::new(kind, f.start, end);
        if f.anchor > 0 {
            self.anchors.insert(f.anchor, n.clone());
        }
        self.attach(n, None);
    }

    /// Hand a finished node to its parent: as a key, a value, an item or the document root.
    fn attach(&mut self, n: Node, key_text: Option<String>) {
        let Some(top) = self.stack.last_mut() else {
            self.doc = Some(n);
            return;
        };
        if !top.is_map {
            top.items.push(n);
        } else if let Some((key, ks, ke)) = top.key.take() {
            top.props.push(Prop { key, key_start: ks, key_end: ke, value: Some(n) });
        } else {
            let text = key_text.unwrap_or_else(|| "?".to_string());
            top.key = Some((text, n.start, n.end));
        }
    }

    fn end_doc(&mut self) {
        while !self.stack.is_empty() {
            self.close(0);
        }
        if let Some(d) = self.doc.take() {
            self.roots.push(d);
        }
    }

    fn finish(mut self) -> Parsed {
        self.end_doc();
        self.parsed.roots = self.roots;
        self.parsed
    }
}

/// `<<: *base` / `<<: [*a, *b]`: add the merged mappings' keys that the mapping does not set itself.
fn merge_keys(props: Vec<Prop>) -> Vec<Prop> {
    if !props.iter().any(|p| p.key == "<<") {
        return props;
    }
    let (merges, mut own): (Vec<Prop>, Vec<Prop>) = props.into_iter().partition(|p| p.key == "<<");
    for m in merges {
        let sources: Vec<Node> = match m.value {
            Some(Node { kind: Kind::Array(items), .. }) => items,
            Some(n) => vec![n],
            None => Vec::new(),
        };
        for src in sources {
            if let Kind::Object(ps) = src.kind {
                for p in ps {
                    if !own.iter().any(|o| o.key == p.key) {
                        own.push(p);
                    }
                }
            }
        }
    }
    own
}
