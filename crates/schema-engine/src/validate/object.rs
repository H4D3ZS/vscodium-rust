//! Object keywords.

use super::{Out, Scope, Validator};
use crate::ast::{Kind, Node, Prop};
use serde_json::Value;

pub(super) fn check<'a>(v: &Validator<'a>, node: &Node, schema: &'a Value, sc: &Scope, out: &mut Out) {
    let Kind::Object(props) = &node.kind else { return };
    properties(v, props, schema, sc, out);
    if let Some(Value::Array(req)) = schema.get("required") {
        let (s, e) = sc.key.unwrap_or((node.start, node.start + 1));
        for name in req.iter().filter_map(Value::as_str) {
            if !props.iter().any(|p| p.key == name) {
                out.problems.push(v.problem(s, e, "required", format!("Missing property \"{name}\".")));
            }
        }
    }
    let n = props.len() as u64;
    if let Some(m) = schema.get("minProperties").and_then(super::scalar::count).filter(|m| n < *m) {
        out.problems.push(v.at_node(node, "minProperties", format!("Object has fewer properties than the required number of {m}")));
    }
    if let Some(m) = schema.get("maxProperties").and_then(super::scalar::count).filter(|m| n > *m) {
        out.problems.push(v.at_node(node, "maxProperties", format!("Object has more properties than limit of {m}.")));
    }
    if let Some(ps) = schema.get("propertyNames") {
        for p in props {
            let key = Node::new(Kind::String(p.key.clone()), p.key_start, p.key_end);
            let o = v.validate(&key, ps, &Scope { key: None, ..sc.clone() });
            if !o.ok() {
                let msg = format!("Property name \"{}\" does not match the schema.", p.key);
                out.problems.push(v.problem(p.key_start, p.key_end, "propertyNames", msg));
            }
        }
    }
    dependencies(v, node, props, schema, sc, out);
}

fn properties<'a>(v: &Validator<'a>, props: &[Prop], schema: &'a Value, sc: &Scope, out: &mut Out) {
    let named = schema.get("properties").and_then(Value::as_object);
    let patterns = schema.get("patternProperties").and_then(Value::as_object);
    let additional = schema.get("additionalProperties");
    let track = v.need_all();
    let compiled: Vec<_> = patterns
        .map(|m| m.iter().filter_map(|(p, s)| v.regex(p).map(|re| (re, s))).collect())
        .unwrap_or_default();
    for p in props {
        let mut matched = false;
        let child = p.value.as_ref();
        let run = |s: &'a Value, out: &mut Out| {
            if let Some(c) = child {
                let o = v.validate(c, s, &Scope { key: Some((p.key_start, p.key_end)), ..sc.clone() });
                out.merge_problems(o);
            }
        };
        if let Some(s) = named.and_then(|m| m.get(&p.key)) {
            matched = true;
            run(s, out);
        }
        for (re, s) in &compiled {
            if re.is_match(&p.key).unwrap_or(false) {
                matched = true;
                run(s, out);
            }
        }
        if !matched {
            match additional {
                Some(Value::Bool(false)) => {
                    let msg = format!("Property {} is not allowed.", p.key);
                    out.problems.push(v.problem(p.key_start, p.key_end, "additionalProperties", msg));
                }
                Some(s @ Value::Object(_)) => run(s, out),
                _ => {}
            }
        }
        if track && (matched || additional.is_some()) {
            out.props.insert(p.key.clone());
        }
    }
}

fn dependencies<'a>(v: &Validator<'a>, node: &Node, props: &[Prop], schema: &'a Value, sc: &Scope, out: &mut Out) {
    let has = |k: &str| props.iter().any(|p| p.key == k);
    for kw in ["dependencies", "dependentRequired", "dependentSchemas"] {
        let Some(map) = schema.get(kw).and_then(Value::as_object) else { continue };
        for (k, dep) in map.iter().filter(|(k, _)| has(k)) {
            match dep {
                Value::Array(req) => {
                    for r in req.iter().filter_map(Value::as_str).filter(|r| !has(r)) {
                        let msg = format!("Object is missing property {r} required by property {k}.");
                        out.problems.push(v.at_node(node, "dependencies", msg));
                    }
                }
                s => {
                    let o = v.validate(node, s, sc);
                    out.merge(o);
                }
            }
        }
    }
}
