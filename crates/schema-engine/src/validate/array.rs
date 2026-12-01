//! Array keywords.

use super::{Out, Scope, Validator};
use crate::ast::{Kind, Node};
use serde_json::Value;
use std::collections::HashSet;

pub(super) fn check<'a>(v: &Validator<'a>, node: &Node, schema: &'a Value, sc: &Scope, out: &mut Out) {
    let Kind::Array(items) = &node.kind else { return };
    let n = items.len() as u64;
    if let Some(m) = schema.get("minItems").and_then(super::scalar::count).filter(|m| n < *m) {
        out.problems.push(v.at_node(node, "minItems", format!("Array has too few items. Expected {m} or more.")));
    }
    if let Some(m) = schema.get("maxItems").and_then(super::scalar::count).filter(|m| n > *m) {
        out.problems.push(v.at_node(node, "maxItems", format!("Array has too many items. Expected {m} or fewer.")));
    }
    if schema.get("uniqueItems").and_then(Value::as_bool) == Some(true) && has_duplicates(items) {
        out.problems.push(v.at_node(node, "uniqueItems", "Array has duplicate items.".into()));
    }
    positional(v, items, schema, sc, out);
    contains(v, node, items, schema, sc, out);
}

fn at<'a>(v: &Validator<'a>, item: &Node, s: &'a Value, sc: &Scope, out: &mut Out) {
    let o = v.validate(item, s, &Scope { key: None, ..sc.clone() });
    out.merge_problems(o);
}

fn positional<'a>(v: &Validator<'a>, items: &[Node], schema: &'a Value, sc: &Scope, out: &mut Out) {
    let items_kw = schema.get("items");
    let (prefix, rest): (Option<&'a Vec<Value>>, Option<&'a Value>) = if sc.dialect.tuple_items_keyword() {
        match items_kw {
            Some(Value::Array(t)) => (Some(t), schema.get("additionalItems")),
            Some(s) => (None, Some(s)),
            None => (None, None),
        }
    } else {
        (schema.get("prefixItems").and_then(Value::as_array), items_kw)
    };
    let plen = prefix.map_or(0, Vec::len);
    for (i, item) in items.iter().enumerate() {
        match prefix.and_then(|p| p.get(i)) {
            Some(s) => at(v, item, s, sc, out),
            None if i >= plen => {
                if let Some(s) = rest {
                    at(v, item, s, sc, out);
                }
            }
            None => {}
        }
    }
    out.items = out.items.max(plen.min(items.len()));
    if rest.is_some() {
        out.all_items = true;
    }
}

fn contains<'a>(v: &Validator<'a>, node: &Node, items: &[Node], schema: &'a Value, sc: &Scope, out: &mut Out) {
    let Some(cs) = schema.get("contains") else { return };
    let mut hits = 0u64;
    for (i, item) in items.iter().enumerate() {
        if v.validate(item, cs, &Scope { key: None, ..sc.clone() }).ok() {
            hits += 1;
            out.contains.insert(i);
        }
    }
    let draft2019 = sc.dialect >= crate::dialect::Dialect::Draft2019;
    let min = if draft2019 { schema.get("minContains").and_then(super::scalar::count).unwrap_or(1) } else { 1 };
    if hits < min || (hits == 0 && min == 0 && !draft2019) {
        let msg = if min <= 1 {
            "Array does not contain required item.".to_string()
        } else {
            format!("Array has too few items that match the contains contraint. Expected {min} or more.")
        };
        out.problems.push(v.at_node(node, "contains", msg));
    }
    if let Some(max) = schema.get("maxContains").and_then(super::scalar::count).filter(|m| draft2019 && hits > *m) {
        let msg = format!("Array has too many items matching the contains constraint. Expected {max} or fewer.");
        out.problems.push(v.at_node(node, "maxContains", msg));
    }
}

fn canon(val: &Value, buf: &mut String) {
    match val {
        Value::Number(n) => buf.push_str(&format!("n{}", n.as_f64().unwrap_or(f64::NAN))),
        Value::Array(a) => {
            buf.push('[');
            a.iter().for_each(|x| {
                canon(x, buf);
                buf.push(',');
            });
            buf.push(']');
        }
        Value::Object(m) => {
            let mut keys: Vec<_> = m.keys().collect();
            keys.sort();
            buf.push('{');
            for k in keys {
                buf.push_str(&format!("{k:?}:"));
                canon(&m[k], buf);
                buf.push(',');
            }
            buf.push('}');
        }
        other => buf.push_str(&other.to_string()),
    }
}

fn has_duplicates(items: &[Node]) -> bool {
    let mut seen = HashSet::with_capacity(items.len());
    items.iter().any(|n| {
        let mut s = String::new();
        canon(&n.to_value(), &mut s);
        !seen.insert(s)
    })
}
