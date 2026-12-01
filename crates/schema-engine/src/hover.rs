//! Hover text (title, description, enum value docs) from the matching schemas.

use crate::ast::{Kind, Node};
use crate::complete::{node_at, with_placeholder, Request};
use crate::validate::{json_eq, validate_schema, Options};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct Hover {
    pub markdown: String,
    pub range: (usize, usize),
}

pub fn hover(req: &Request) -> Option<Hover> {
    let loc = req.root.locate(req.offset);
    let (path, range, hole) = match loc.key_of {
        Some(p) => (loc.path.clone(), (p.key_start, p.key_end), p.value.is_none()),
        None if matches!(loc.node.kind, Kind::Object(_) | Kind::Array(_)) => return None,
        None => (loc.path.clone(), (loc.node.start, loc.node.end), false),
    };
    let owned;
    let tree: &Node = if hole {
        owned = with_placeholder(req.root, &path, range.1);
        &owned
    } else {
        req.root
    };
    let schema = req.reg.doc_for(req.schema_uri)?;
    let opts = Options { collect_matches: true, max_problems: 1, check_formats: false };
    let report = validate_schema(req.reg, schema, req.schema_uri, tree, &opts);
    let target = node_at(tree, &path)?;
    let addr = target as *const Node as usize;
    let value = target.to_value();
    let mut parts: Vec<String> = Vec::new();
    let mut title: Option<&str> = None;
    for m in report.matches.iter().filter(|m| m.node == addr) {
        let s = m.schema;
        title = title.or_else(|| s.get("title").and_then(Value::as_str));
        let text = ["markdownDescription", "description"].iter().find_map(|k| s.get(*k).and_then(Value::as_str));
        if let Some(t) = text.filter(|t| !parts.iter().any(|p| p == t)) {
            parts.push(t.to_string());
        }
        if loc.key_of.is_none() {
            if let Some(d) = enum_doc(s, &value) {
                parts.push(d);
            }
        }
        if let Some(d) = s.get("deprecationMessage").and_then(Value::as_str) {
            parts.push(format!("*Deprecated:* {d}"));
        }
    }
    if parts.is_empty() && title.is_none() {
        return None;
    }
    let mut md = String::new();
    if let Some(t) = title {
        md.push_str(&format!("**{t}**"));
        if !parts.is_empty() {
            md.push_str("\n\n");
        }
    }
    md.push_str(&parts.join("\n\n"));
    Some(Hover { markdown: md, range })
}

fn enum_doc(s: &Value, value: &Value) -> Option<String> {
    let idx = s.get("enum")?.as_array()?.iter().position(|e| json_eq(e, value))?;
    ["markdownEnumDescriptions", "enumDescriptions"].iter().find_map(|k| s.get(*k)?.get(idx)?.as_str()).map(String::from)
}
