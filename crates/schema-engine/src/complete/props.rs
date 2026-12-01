//! Property-name candidates and object-level `defaultSnippets`.

use super::render::{body_text, escape_snippet, value_text, Syntax};
use super::{doc_of, follow, CandKind, Candidate, Request};
use crate::ast::{Kind, Node};
use crate::validate::Match;
use serde_json::Value;
use std::collections::HashSet;

pub(super) fn candidates(
    req: &Request,
    ms: &[&Match],
    obj: &Node,
    range: (usize, usize),
    has_colon: bool,
    cursor_key: Option<&str>,
) -> Vec<Candidate> {
    let Kind::Object(existing) = &obj.kind else { return Vec::new() };
    let present: HashSet<&str> = existing.iter().map(|p| p.key.as_str()).filter(|k| Some(*k) != cursor_key).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for m in ms {
        let required: Vec<&str> = m.schema.get("required").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        if let Some(props) = m.schema.get("properties").and_then(Value::as_object) {
            for (k, sub) in props {
                if present.contains(k.as_str()) || !seen.insert(k.clone()) {
                    continue;
                }
                out.push(property(req, m, k, sub, required.contains(&k.as_str()), range, has_colon));
            }
        }
        snippets(req, m, range, &mut out);
    }
    out
}

fn property(req: &Request, m: &Match, key: &str, sub: &Value, required: bool, range: (usize, usize), has_colon: bool) -> Candidate {
    let (res, _) = follow(req.reg, &m.base, sub);
    let doc = doc_of(sub).or_else(|| doc_of(res));
    let deprecated = res.get("deprecated").and_then(Value::as_bool) == Some(true) || res.get("deprecationMessage").is_some();
    let key_text = match req.syntax {
        Syntax::Json => Value::String(key.to_string()).to_string(),
        Syntax::Yaml => key.to_string(),
    };
    let insert = if has_colon { key_text } else { format!("{}{}", key_text, value_part(req.syntax, res)) };
    let detail = res.get("title").and_then(Value::as_str).map(String::from).or_else(|| type_label(res));
    Candidate {
        label: key.to_string(),
        kind: CandKind::Property,
        insert,
        is_snippet: !has_colon,
        detail,
        doc,
        sort: format!("{}{key}", if required { "0" } else { "1" }),
        range,
        deprecated,
    }
}

fn type_label(s: &Value) -> Option<String> {
    match s.get("type")? {
        Value::String(t) => Some(t.clone()),
        Value::Array(a) => Some(a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" | ")),
        _ => None,
    }
}

fn first_type(s: &Value) -> Option<&str> {
    match s.get("type")? {
        Value::String(t) => Some(t),
        Value::Array(a) => a.iter().find_map(Value::as_str),
        _ => None,
    }
}

/// Text after the key: separator plus a snippet placeholder fitting the value type.
fn value_part(syntax: Syntax, s: &Value) -> String {
    let ty = first_type(s);
    let choices = s.get("enum").and_then(Value::as_array).filter(|a| a.len() > 1 && a.len() <= 20);
    let default = s.get("default");
    let single = s.get("const").or_else(|| s.get("enum").and_then(Value::as_array).filter(|a| a.len() == 1).map(|a| &a[0]));
    let scalar = |syntax: Syntax| -> String {
        if let Some(v) = default.or(single) {
            return match v {
                Value::String(t) if syntax == Syntax::Json => format!("\"${{1:{}}}\"", escape_snippet(t)),
                Value::String(t) => format!("${{1:{}}}", escape_snippet(t)),
                other => format!("${{1:{}}}", value_text(other, syntax, true)),
            };
        }
        if let Some(c) = choices {
            let items: Vec<String> = c.iter().map(|v| value_text(v, syntax, false).replace([',', '|'], "")).collect();
            return format!("${{1|{}|}}", items.join(","));
        }
        match (ty, syntax) {
            (Some("string"), Syntax::Json) => "\"$1\"".into(),
            (Some("number" | "integer"), _) => "${1:0}".into(),
            (Some("boolean"), _) => "${1:false}".into(),
            (Some("null"), _) => "${1:null}".into(),
            _ => "$1".into(),
        }
    };
    match (syntax, ty) {
        (Syntax::Json, Some("object")) if default.is_none() => ": {$1}".into(),
        (Syntax::Json, Some("array")) if default.is_none() => ": [$1]".into(),
        (Syntax::Json, _) => format!(": {}", scalar(syntax)),
        (Syntax::Yaml, Some("object")) if default.is_none() => ":\n  $0".into(),
        (Syntax::Yaml, Some("array")) if default.is_none() => ":\n  - $0".into(),
        (Syntax::Yaml, _) => format!(": {}", scalar(syntax)),
    }
}

fn snippets(req: &Request, m: &Match, range: (usize, usize), out: &mut Vec<Candidate>) {
    let Some(list) = m.schema.get("defaultSnippets").and_then(Value::as_array) else { return };
    for sn in list {
        let Some(body) = sn.get("body").filter(|b| b.is_object()) else { continue };
        let mut text = body_text(body, req.syntax, "");
        if req.syntax == Syntax::Json {
            text = strip_braces(&text);
        }
        let label = sn
            .get("label")
            .and_then(Value::as_str)
            .map(String::from)
            .or_else(|| body.as_object().and_then(|o| o.keys().next().cloned()))
            .unwrap_or_else(|| "snippet".into());
        out.push(Candidate {
            label: label.clone(),
            kind: CandKind::Snippet,
            insert: text,
            is_snippet: true,
            detail: sn.get("description").and_then(Value::as_str).map(String::from),
            doc: doc_of(sn),
            sort: format!("2{label}"),
            range,
            deprecated: false,
        });
    }
}

/// Inside an existing object the body is inserted without its outer braces.
fn strip_braces(t: &str) -> String {
    let inner = t.strip_prefix("{\n").and_then(|x| x.strip_suffix("\n}")).unwrap_or(t);
    inner.lines().map(|l| l.strip_prefix("  ").unwrap_or(l)).collect::<Vec<_>>().join("\n")
}
