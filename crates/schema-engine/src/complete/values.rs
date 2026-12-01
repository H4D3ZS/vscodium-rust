//! Value candidates: enum, const, default, examples, booleans, `defaultSnippets`.

use super::render::{body_text, value_text};
use super::{doc_of, CandKind, Candidate, Request};
use crate::validate::Match;
use serde_json::Value;
use std::collections::HashSet;

fn label_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub(super) fn candidates(req: &Request, ms: &[&Match], range: (usize, usize)) -> Vec<Candidate> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut push = |c: Candidate, out: &mut Vec<Candidate>| {
        if seen.insert((c.kind == CandKind::Snippet, c.insert.clone())) {
            out.push(c);
        }
    };
    for m in ms {
        let s = m.schema;
        let describe = |i: usize| -> Option<String> {
            ["markdownEnumDescriptions", "enumDescriptions"].iter().find_map(|k| s.get(*k)?.get(i)?.as_str()).map(String::from)
        };
        let plain = |label: String, v: &Value, detail: Option<&str>, doc: Option<String>, sort: &str| Candidate {
            label,
            kind: CandKind::Value,
            insert: value_text(v, req.syntax, false),
            is_snippet: false,
            detail: detail.map(String::from),
            doc,
            sort: sort.to_string(),
            range,
            deprecated: false,
        };
        if let Some(list) = s.get("enum").and_then(Value::as_array) {
            for (i, v) in list.iter().enumerate() {
                push(plain(label_of(v), v, None, describe(i).or_else(|| doc_of(s)), &format!("0{i:04}")), &mut out);
            }
        }
        if let Some(v) = s.get("const") {
            push(plain(label_of(v), v, None, doc_of(s), "0"), &mut out);
        }
        if let Some(v) = s.get("default") {
            push(plain(label_of(v), v, Some("Default value"), doc_of(s), "1"), &mut out);
        }
        if let Some(list) = s.get("examples").and_then(Value::as_array) {
            for v in list.iter().take(10) {
                push(plain(label_of(v), v, Some("Example value"), None, "2"), &mut out);
            }
        }
        let types: Vec<&str> = match s.get("type") {
            Some(Value::String(t)) => vec![t],
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        if types.contains(&"boolean") && s.get("enum").is_none() {
            for b in [true, false] {
                push(plain(b.to_string(), &Value::Bool(b), None, None, "3"), &mut out);
            }
        }
        if types.contains(&"null") {
            push(plain("null".into(), &Value::Null, None, None, "4"), &mut out);
        }
        for sn in s.get("defaultSnippets").and_then(Value::as_array).into_iter().flatten() {
            let Some(body) = sn.get("body") else { continue };
            let text = match body {
                Value::String(t) => t.clone(),
                other => body_text(other, req.syntax, ""),
            };
            let label = sn.get("label").and_then(Value::as_str).map_or_else(|| label_of(body), String::from);
            let c = Candidate {
                label: label.clone(),
                kind: CandKind::Snippet,
                insert: text,
                is_snippet: true,
                detail: sn.get("description").and_then(Value::as_str).map(String::from),
                doc: doc_of(sn),
                sort: format!("5{label}"),
                range,
                deprecated: false,
            };
            push(c, &mut out);
        }
    }
    out
}
