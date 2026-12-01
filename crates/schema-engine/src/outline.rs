//! Document symbols, folding ranges and selection chains straight from the tree.

use crate::ast::{Kind, Node};
use crate::line_index::LineIndex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymKind {
    Object,
    Array,
    String,
    Number,
    Boolean,
    Null,
}

#[derive(Debug, Clone)]
pub struct Symbol {
    pub name: String,
    pub detail: Option<String>,
    pub kind: SymKind,
    /// Whole entry (`"key": value`).
    pub range: (usize, usize),
    /// The key (or the value for array items).
    pub selection: (usize, usize),
    pub children: Vec<Symbol>,
}

pub const MAX_SYMBOLS: usize = 20_000;

fn kind_of(n: &Node) -> SymKind {
    match &n.kind {
        Kind::Object(_) => SymKind::Object,
        Kind::Array(_) => SymKind::Array,
        Kind::String(_) => SymKind::String,
        Kind::Number(_) => SymKind::Number,
        Kind::Bool(_) => SymKind::Boolean,
        Kind::Null => SymKind::Null,
    }
}

fn detail(n: &Node) -> Option<String> {
    match &n.kind {
        Kind::String(s) => Some(s.chars().take(60).collect()),
        Kind::Number(x) => Some(x.to_string()),
        Kind::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Symbols for one root node. Stops after [`MAX_SYMBOLS`] entries.
pub fn symbols(root: &Node) -> Vec<Symbol> {
    let mut budget = MAX_SYMBOLS;
    children_of(root, &mut budget)
}

fn children_of(n: &Node, budget: &mut usize) -> Vec<Symbol> {
    let mut out = Vec::new();
    match &n.kind {
        Kind::Object(props) => {
            for p in props {
                if *budget == 0 {
                    break;
                }
                *budget -= 1;
                let (kind, det, kids, end) = match &p.value {
                    Some(v) => (kind_of(v), detail(v), children_of(v, budget), v.end.max(p.key_end)),
                    None => (SymKind::Null, None, Vec::new(), p.key_end),
                };
                out.push(Symbol { name: p.key.clone(), detail: det, kind, range: (p.key_start, end), selection: (p.key_start, p.key_end), children: kids });
            }
        }
        Kind::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                if *budget == 0 {
                    break;
                }
                *budget -= 1;
                out.push(Symbol { name: i.to_string(), detail: detail(v), kind: kind_of(v), range: (v.start, v.end), selection: (v.start, v.end), children: children_of(v, budget) });
            }
        }
        _ => {}
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldKind {
    Region,
    Comment,
}

/// Multi-line containers and block comments as `(start_line, end_line, kind)`.
pub fn folding(roots: &[Node], comments: &[(usize, usize)], text: &str, li: &LineIndex) -> Vec<(u32, u32, FoldKind)> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut add = |s: usize, e: usize, k: FoldKind| {
        let (a, b) = (li.pos(text, s).line, li.pos(text, e.saturating_sub(1).max(s)).line);
        if b > a && seen.insert((a, k == FoldKind::Comment)) && out.len() < 50_000 {
            out.push((a, b, k));
        }
    };
    fn walk(n: &Node, own: bool, add: &mut dyn FnMut(usize, usize, FoldKind)) {
        if own && matches!(n.kind, Kind::Object(_) | Kind::Array(_)) {
            add(n.start, n.end, FoldKind::Region);
        }
        if let Kind::Object(props) = &n.kind {
            for p in props.iter().filter_map(|p| p.value.as_ref().map(|v| (p, v))) {
                let (prop, v) = p;
                let container = matches!(v.kind, Kind::Object(_) | Kind::Array(_));
                if container {
                    add(prop.key_start, v.end, FoldKind::Region);
                }
                walk(v, !container, add);
            }
        } else {
            n.children().into_iter().for_each(|c| walk(c, true, add));
        }
    }
    roots.iter().for_each(|r| walk(r, true, &mut add));
    comments.iter().for_each(|(s, e)| add(*s, *e, FoldKind::Comment));
    out
}

/// Nested ranges around `offset`, innermost first (for expand selection).
pub fn selection_chain(roots: &[Node], offset: usize) -> Vec<(usize, usize)> {
    let mut chain: Vec<(usize, usize)> = Vec::new();
    let Some(root) = roots.iter().find(|r| r.contains(offset)) else { return chain };
    let mut cur = root;
    chain.push((cur.start, cur.end));
    loop {
        let next = match &cur.kind {
            Kind::Object(props) => props.iter().find(|p| offset >= p.key_start && offset <= p.value.as_ref().map_or(p.key_end, |v| v.end)).map(|p| {
                if offset <= p.key_end {
                    chain.push((p.key_start, p.value.as_ref().map_or(p.key_end, |v| v.end)));
                    chain.push((p.key_start, p.key_end));
                    None
                } else {
                    chain.push((p.key_start, p.value.as_ref().map_or(p.key_end, |v| v.end)));
                    p.value.as_ref()
                }
            }),
            Kind::Array(items) => items.iter().find(|i| i.contains(offset)).map(Some),
            _ => None,
        };
        match next.flatten() {
            Some(n) => {
                chain.push((n.start, n.end));
                cur = n;
            }
            None => break,
        }
    }
    chain.dedup();
    chain.reverse();
    chain
}
