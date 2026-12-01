//! Selection ranges: word -> value -> declaration -> body -> rule -> ...

use crate::doc::Doc;
use crate::scan::{Kind, Node, Span};
use crate::text::is_ident_byte;
use serde_json::{json, Value};

pub fn selection_ranges(doc: &Doc, positions: &[Value]) -> Vec<Value> {
    positions.iter().map(|p| one(doc, doc.offset(p))).collect()
}

fn word_at(doc: &Doc, off: usize) -> Option<Span> {
    let b = doc.text.as_bytes();
    let (mut s, mut e) = (off.min(b.len()), off.min(b.len()));
    while s > 0 && is_ident_byte(b[s - 1]) {
        s -= 1;
    }
    while e < b.len() && is_ident_byte(b[e]) {
        e += 1;
    }
    (s < e).then_some((s, e))
}

fn collect(nodes: &[Node], off: usize, out: &mut Vec<Span>) {
    for n in nodes {
        if off < n.start || off > n.end {
            continue;
        }
        out.push((n.start, n.end));
        if matches!(n.kind, Kind::Decl | Kind::Var) && off >= n.value.0 && off <= n.value.1 {
            out.push(n.value);
        }
        if let Some((s, e)) = n.body {
            if off >= s && off <= e {
                out.push((s, e));
            }
        }
        collect(&n.children, off, out);
    }
}

fn one(doc: &Doc, off: usize) -> Value {
    let mut spans: Vec<Span> = Vec::new();
    spans.extend(word_at(doc, off));
    collect(&doc.sheet.nodes, off, &mut spans);
    spans.push((0, doc.text.len()));
    spans.sort_by_key(|&(s, e)| (e - s, s));
    spans.dedup();
    // Keep only a strictly nesting chain, smallest first.
    let mut chain: Vec<Span> = Vec::new();
    for sp in spans {
        match chain.last() {
            Some(&(ls, le)) if !(sp.0 <= ls && sp.1 >= le) => continue,
            Some(&last) if last == sp => continue,
            _ => chain.push(sp),
        }
    }
    let mut node: Option<Value> = None;
    for sp in chain.into_iter().rev() {
        let mut v = json!({"range": doc.span_range(sp)});
        if let Some(p) = node.take() {
            v["parent"] = p;
        }
        node = Some(v);
    }
    node.unwrap_or_else(|| json!({"range": doc.range(off, off)}))
}
