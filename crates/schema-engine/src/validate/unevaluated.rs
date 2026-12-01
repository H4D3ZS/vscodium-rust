//! `unevaluatedProperties` / `unevaluatedItems`, run after every sibling keyword.

use super::{Out, Scope, Validator};
use crate::ast::{Kind, Node};
use serde_json::Value;

pub(super) fn check<'a>(v: &Validator<'a>, node: &Node, schema: &'a Value, sc: &Scope, out: &mut Out) {
    match &node.kind {
        Kind::Object(props) => {
            let Some(s) = schema.get("unevaluatedProperties") else { return };
            let todo: Vec<_> = props.iter().filter(|p| !out.props.contains(&p.key)).collect();
            for p in todo {
                if matches!(s, Value::Bool(false)) {
                    let msg = format!("Property {} is not allowed.", p.key);
                    out.problems.push(v.problem(p.key_start, p.key_end, "unevaluatedProperties", msg));
                } else if let Some(c) = &p.value {
                    let o = v.validate(c, s, &Scope { key: Some((p.key_start, p.key_end)), ..sc.clone() });
                    out.merge_problems(o);
                }
                out.props.insert(p.key.clone());
            }
        }
        Kind::Array(items) => {
            let Some(s) = schema.get("unevaluatedItems") else { return };
            if out.all_items {
                return;
            }
            for (i, item) in items.iter().enumerate().skip(out.items) {
                if out.contains.contains(&i) {
                    continue;
                }
                let o = v.validate(item, s, &Scope { key: None, ..sc.clone() });
                out.merge_problems(o);
            }
            out.all_items = true;
        }
        _ => {}
    }
}
