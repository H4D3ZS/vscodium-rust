//! Completion candidates from the schemas matching the node under the cursor.

mod props;
pub mod render;
mod values;

use crate::ast::{Kind, Node, Seg};
use crate::registry::Registry;
use crate::validate::{validate_schema, Match, Options};
pub use render::Syntax;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandKind {
    Property,
    Value,
    Snippet,
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub label: String,
    pub kind: CandKind,
    pub insert: String,
    pub is_snippet: bool,
    pub detail: Option<String>,
    pub doc: Option<String>,
    pub sort: String,
    /// Byte range the insert text replaces.
    pub range: (usize, usize),
    pub deprecated: bool,
}

pub struct Request<'a> {
    pub reg: &'a Registry,
    pub schema_uri: &'a str,
    pub root: &'a Node,
    pub text: &'a str,
    pub offset: usize,
    pub syntax: Syntax,
    /// Override for "the key under the cursor already has a colon" (`None`: look at `text`).
    pub key_colon: Option<bool>,
}

pub(crate) enum Ctx {
    Key { obj: Vec<Seg>, range: (usize, usize), has_colon: bool, cursor_key: Option<String> },
    Value { path: Vec<Seg>, range: (usize, usize), placeholder: bool },
}

fn colon_between(text: &str, a: usize, b: usize) -> bool {
    text.get(a..b.min(text.len())).is_some_and(|s| s.contains(':'))
}

fn context(req: &Request) -> Ctx {
    let off = req.offset;
    let loc = req.root.locate(off);
    let mut path = loc.path.clone();
    match &loc.node.kind {
        Kind::Object(props) => {
            if let Some(p) = loc.key_of {
                path.pop();
                let after = req.text.get(p.key_end..).unwrap_or("").trim_start();
                let has_colon = req.key_colon.unwrap_or_else(|| after.starts_with(':'));
                return Ctx::Key { obj: path, range: (p.key_start, p.key_end), has_colon, cursor_key: Some(p.key.clone()) };
            }
            let open = props.iter().find(|p| p.value.is_none() && p.key_end <= off && colon_between(req.text, p.key_end, off));
            match open {
                Some(p) => {
                    path.push(Seg::Key(p.key.clone()));
                    Ctx::Value { path, range: (off, off), placeholder: true }
                }
                None => Ctx::Key { obj: path, range: (off, off), has_colon: false, cursor_key: None },
            }
        }
        Kind::Array(items) => {
            path.push(Seg::Index(items.iter().filter(|i| i.end < off).count()));
            Ctx::Value { path, range: (off, off), placeholder: true }
        }
        _ => Ctx::Value { path, range: (loc.node.start, loc.node.end), placeholder: false },
    }
}

pub(crate) fn node_at<'a>(root: &'a Node, path: &[Seg]) -> Option<&'a Node> {
    let mut cur = root;
    for seg in path {
        cur = match (seg, &cur.kind) {
            (Seg::Key(k), Kind::Object(ps)) => ps.iter().find(|p| &p.key == k)?.value.as_ref()?,
            (Seg::Index(i), Kind::Array(items)) => items.get(*i)?,
            _ => return None,
        };
    }
    Some(cur)
}

fn node_at_mut<'a>(root: &'a mut Node, path: &[Seg]) -> Option<&'a mut Node> {
    let mut cur = root;
    for seg in path {
        cur = match (seg, &mut cur.kind) {
            (Seg::Key(k), Kind::Object(ps)) => ps.iter_mut().find(|p| &p.key == k)?.value.as_mut()?,
            (Seg::Index(i), Kind::Array(items)) => items.get_mut(*i)?,
            _ => return None,
        };
    }
    Some(cur)
}

/// Copy of the tree with an empty `null` node where the new value would go.
pub(crate) fn with_placeholder(root: &Node, path: &[Seg], at: usize) -> Node {
    let mut tree = root.clone();
    let hole = Node::new(Kind::Null, at, at);
    let Some((last, parent_path)) = path.split_last() else { return tree };
    if let Some(parent) = node_at_mut(&mut tree, parent_path) {
        match (last, &mut parent.kind) {
            (Seg::Key(k), Kind::Object(ps)) => {
                if let Some(p) = ps.iter_mut().find(|p| &p.key == k) {
                    p.value = Some(hole);
                }
            }
            (Seg::Index(i), Kind::Array(items)) => items.insert((*i).min(items.len()), hole),
            _ => {}
        }
    }
    tree
}

/// Shallow `$ref` chain: the schema that actually describes `s`.
pub(crate) fn follow<'a>(reg: &'a Registry, base: &str, s: &'a Value) -> (&'a Value, String) {
    let (mut cur, mut b) = (s, base.to_string());
    for _ in 0..8 {
        let Some(r) = cur.get("$ref").and_then(Value::as_str) else { break };
        match reg.resolve(&b, r) {
            Some(res) => {
                cur = res.schema;
                b = res.base;
            }
            None => break,
        }
    }
    (cur, b)
}

pub(crate) fn doc_of(s: &Value) -> Option<String> {
    ["markdownDescription", "description"].iter().find_map(|k| s.get(*k).and_then(Value::as_str)).map(String::from)
}

pub fn complete(req: &Request) -> Vec<Candidate> {
    let ctx = context(req);
    let owned;
    let tree: &Node = match &ctx {
        Ctx::Value { path, range, placeholder: true } => {
            owned = with_placeholder(req.root, path, range.0);
            &owned
        }
        _ => req.root,
    };
    let Some(schema) = req.reg.doc_for(req.schema_uri) else { return Vec::new() };
    let opts = Options { collect_matches: true, max_problems: 1, check_formats: false };
    let report = validate_schema(req.reg, schema, req.schema_uri, tree, &opts);
    let target_path = match &ctx {
        Ctx::Key { obj, .. } => obj,
        Ctx::Value { path, .. } => path,
    };
    let Some(target) = node_at(tree, target_path) else { return Vec::new() };
    let addr = target as *const Node as usize;
    let ms: Vec<&Match> = report.matches.iter().filter(|m| m.node == addr).collect();
    let mut out = match &ctx {
        Ctx::Key { range, has_colon, cursor_key, .. } => props::candidates(req, &ms, target, *range, *has_colon, cursor_key.as_deref()),
        Ctx::Value { range, .. } => values::candidates(req, &ms, *range),
    };
    out.sort_by(|a, b| a.sort.cmp(&b.sort));
    out
}
