//! Expansion of the parsed item tree: repeats, numbering, implicit names.
use super::parse::{Attr, Elem, Item, Kind};
use super::snippets;

/// Maximum number of expanded nodes.
pub const MAX_NODES: usize = 5000;

#[derive(Debug)]
pub enum Node {
    Text(String),
    Elem(NodeElem),
}

#[derive(Debug)]
pub struct NodeElem {
    pub name: String,
    pub attrs: Vec<Attr>,
    pub children: Vec<Node>,
}

#[derive(Clone, Copy)]
struct Ctx {
    idx: usize,
    count: usize,
}

pub fn expand(items: &[Item]) -> Result<Vec<Node>, String> {
    let mut budget = MAX_NODES;
    let mut out = Vec::new();
    walk(items, "", Ctx { idx: 0, count: 1 }, &mut budget, &mut out)?;
    Ok(out)
}

fn walk(items: &[Item], parent: &str, ctx: Ctx, budget: &mut usize, out: &mut Vec<Node>) -> Result<(), String> {
    for item in items {
        let reps = item.mult.unwrap_or(1);
        for i in 0..reps {
            let c = if item.mult.is_some() { Ctx { idx: i, count: reps } } else { ctx };
            match &item.kind {
                Kind::Group => walk(&item.children, parent, c, budget, out)?,
                Kind::Elem(e) => out.push(build(e, item, parent, c, budget)?),
            }
        }
    }
    Ok(())
}

fn take(budget: &mut usize) -> Result<(), String> {
    *budget = budget.checked_sub(1).ok_or_else(|| format!("expansion exceeds {MAX_NODES} nodes"))?;
    Ok(())
}

fn build(e: &Elem, item: &Item, parent: &str, ctx: Ctx, budget: &mut usize) -> Result<Node, String> {
    take(budget)?;
    let name = match &e.name {
        Some(n) => number(n, ctx),
        None if e.attrs.is_empty() => {
            if !item.children.is_empty() {
                return Err("a text node cannot have children".to_string());
            }
            return Ok(Node::Text(number(e.text.as_deref().unwrap_or(""), ctx)));
        }
        None => snippets::implicit_name(parent).to_string(),
    };
    let attrs = e
        .attrs
        .iter()
        .map(|a| Attr { name: number(&a.name, ctx), value: a.value.as_ref().map(|v| number(v, ctx)) })
        .collect();
    let mut children = Vec::new();
    if let Some(t) = &e.text {
        take(budget)?;
        children.push(Node::Text(number(t, ctx)));
    }
    walk(&item.children, &name, ctx, budget, &mut children)?;
    Ok(Node::Elem(NodeElem { name, attrs, children }))
}

/// Substitute `$`, `$$`, `$@-`, `$@3`, `$@-3` item numbering.
fn number(s: &str, c: Ctx) -> String {
    if !s.contains('$') {
        return s.to_string();
    }
    let ch: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < ch.len() {
        if ch[i] == '\\' && ch.get(i + 1) == Some(&'$') {
            out.push('$');
            i += 2;
            continue;
        }
        if ch[i] != '$' {
            out.push(ch[i]);
            i += 1;
            continue;
        }
        let mut width = 0;
        while i < ch.len() && ch[i] == '$' {
            width += 1;
            i += 1;
        }
        let (mut rev, mut base) = (false, 1usize);
        if i < ch.len() && ch[i] == '@' {
            i += 1;
            if i < ch.len() && ch[i] == '-' {
                rev = true;
                i += 1;
            }
            let mut d = String::new();
            while i < ch.len() && ch[i].is_ascii_digit() && d.len() < 6 {
                d.push(ch[i]);
                i += 1;
            }
            if let Ok(b) = d.parse() {
                base = b;
            }
        }
        let v = if rev { base + c.count - 1 - c.idx } else { base + c.idx };
        out.push_str(&format!("{v:0>width$}"));
    }
    out
}
