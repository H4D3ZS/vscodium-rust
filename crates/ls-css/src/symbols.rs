//! Document symbols (hierarchical).

use crate::doc::Doc;
use crate::scan::{Kind, Node};
use serde_json::{json, Value};

const CLASS: u32 = 5;
const METHOD: u32 = 6;
const MODULE: u32 = 2;
const VARIABLE: u32 = 13;
const FUNCTION: u32 = 12;
const MAX_SYMBOLS: usize = 20_000;

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn symbol(doc: &Doc, n: &Node, budget: &mut usize) -> Option<Value> {
    let (name, kind) = match n.kind {
        Kind::Rule => (collapse(doc.str(n.head)), CLASS),
        Kind::AtRule => at_rule_symbol(doc, n)?,
        Kind::Var => (doc.str(n.head).to_string(), VARIABLE),
        Kind::Decl => {
            let h = doc.str(n.head);
            if !h.starts_with("--") {
                return None;
            }
            (h.to_string(), VARIABLE)
        }
    };
    if *budget == 0 || name.is_empty() {
        return None;
    }
    *budget -= 1;
    let children: Vec<Value> = n.children.iter().filter_map(|c| symbol(doc, c, budget)).collect();
    Some(json!({
        "name": name,
        "kind": kind,
        "range": doc.range(n.start, n.end),
        "selectionRange": doc.span_range(n.head),
        "children": children,
    }))
}

fn at_rule_symbol(doc: &Doc, n: &Node) -> Option<(String, u32)> {
    let head = doc.str(n.head);
    let prelude = collapse(doc.str(n.value));
    match head {
        "@mixin" => Some((prelude.split('(').next().unwrap_or("").trim().to_string(), METHOD)),
        "@function" => Some((prelude.split('(').next().unwrap_or("").trim().to_string(), FUNCTION)),
        "@media" | "@supports" | "@container" | "@layer" | "@keyframes" | "@font-face" | "@page"
        | "@property" | "@scope" | "@starting-style" => {
            n.body?;
            Some((format!("{head} {prelude}").trim().to_string(), if head == "@keyframes" { CLASS } else { MODULE }))
        }
        _ if n.body.is_some() => Some((format!("{head} {prelude}").trim().to_string(), MODULE)),
        _ => None,
    }
}

pub fn document_symbols(doc: &Doc) -> Vec<Value> {
    let mut budget = MAX_SYMBOLS;
    doc.sheet.nodes.iter().filter_map(|n| symbol(doc, n, &mut budget)).collect()
}
