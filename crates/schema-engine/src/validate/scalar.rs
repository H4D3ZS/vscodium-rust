//! Keywords that apply to any instance or to numbers and strings.

use super::{Out, Problem, Scope, Severity, Validator};
use crate::ast::{Kind, Node};
use crate::dialect::Dialect;
use serde_json::{Number, Value};
use std::cmp::Ordering;

pub fn cmp_num(a: &Number, b: &Number) -> Option<Ordering> {
    if let (Some(x), Some(y)) = (a.as_i64(), b.as_i64()) {
        return Some(x.cmp(&y));
    }
    if let (Some(x), Some(y)) = (a.as_u64(), b.as_u64()) {
        return Some(x.cmp(&y));
    }
    a.as_f64()?.partial_cmp(&b.as_f64()?)
}

/// JSON equality where `1` equals `1.0` and object key order is irrelevant.
pub fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => cmp_num(x, y) == Some(Ordering::Equal),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_eq(p, q)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, p)| y.get(k).is_some_and(|q| json_eq(p, q)))
        }
        _ => a == b,
    }
}

/// Non-negative integer keyword value; `2.0` counts as 2.
pub(super) fn count(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_f64().filter(|f| *f >= 0.0 && f.fract() == 0.0 && *f < 1e15).map(|f| f as u64))
}

fn is_integer(n: &Number, d: Dialect) -> bool {
    n.is_i64() || n.is_u64() || (d > Dialect::Draft4 && n.as_f64().is_some_and(|f| f.is_finite() && f.fract() == 0.0))
}

fn type_matches(node: &Node, t: &str, d: Dialect) -> bool {
    match (&node.kind, t) {
        (Kind::Null, "null") | (Kind::Bool(_), "boolean") | (Kind::String(_), "string") => true,
        (Kind::Array(_), "array") | (Kind::Object(_), "object") | (Kind::Number(_), "number") => true,
        (Kind::Number(n), "integer") => is_integer(n, d),
        _ => false,
    }
}

fn quoted(list: &[&str]) -> String {
    list.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(", ")
}

fn show(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 80 {
        format!("{}...", s.chars().take(77).collect::<String>())
    } else {
        s
    }
}

pub(super) fn check<'a>(v: &Validator<'a>, node: &Node, schema: &'a Value, sc: &Scope, out: &mut Out) {
    if let Some(t) = schema.get("type") {
        let types: Vec<&str> = match t {
            Value::String(s) => vec![s.as_str()],
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        if !types.is_empty() && !types.iter().any(|t| type_matches(node, t, sc.dialect)) {
            let msg = match types.as_slice() {
                [one] => format!("Incorrect type. Expected \"{one}\"."),
                many => format!("Incorrect type. Expected one of {}.", quoted(many)),
            };
            out.problems.push(v.at_node(node, "type", msg));
        }
    }
    if let Some(Value::Array(vals)) = schema.get("enum") {
        let val = node.to_value();
        if !vals.iter().any(|e| json_eq(e, &val)) {
            let list = vals.iter().map(show).collect::<Vec<_>>().join(", ");
            out.problems.push(v.at_node(node, "enum", format!("Value is not accepted. Valid values: {list}.")));
        }
    }
    if let Some(c) = schema.get("const") {
        if !json_eq(c, &node.to_value()) {
            out.problems.push(v.at_node(node, "const", format!("Value must be {}.", show(c))));
        }
    }
    match &node.kind {
        Kind::Number(n) => number(v, node, n, schema, sc, out),
        Kind::String(s) => string(v, node, s, schema, out),
        _ => {}
    }
}

fn bound(schema: &Value, key: &str) -> Option<Number> {
    schema.get(key).and_then(|x| x.as_number().cloned())
}

fn number<'a>(v: &Validator<'a>, node: &Node, n: &Number, schema: &'a Value, sc: &Scope, out: &mut Out) {
    let legacy = sc.dialect == Dialect::Draft4;
    let flag = |k: &str| legacy && schema.get(k).and_then(Value::as_bool) == Some(true);
    let mut fail = |code: &'static str, msg: String| out.problems.push(v.at_node(node, code, msg));
    if let Some(m) = bound(schema, "minimum") {
        let excl = flag("exclusiveMinimum");
        let c = cmp_num(n, &m);
        if c == Some(Ordering::Less) || (excl && c == Some(Ordering::Equal)) {
            fail("minimum", format!("Value is below the {}minimum of {m}.", if excl { "exclusive " } else { "" }));
        }
    }
    if let Some(m) = bound(schema, "maximum") {
        let excl = flag("exclusiveMaximum");
        let c = cmp_num(n, &m);
        if c == Some(Ordering::Greater) || (excl && c == Some(Ordering::Equal)) {
            fail("maximum", format!("Value is above the {}maximum of {m}.", if excl { "exclusive " } else { "" }));
        }
    }
    if !legacy {
        if let Some(m) = bound(schema, "exclusiveMinimum") {
            if cmp_num(n, &m).is_some_and(|c| c != Ordering::Greater) {
                fail("exclusiveMinimum", format!("Value is below the exclusive minimum of {m}."));
            }
        }
        if let Some(m) = bound(schema, "exclusiveMaximum") {
            if cmp_num(n, &m).is_some_and(|c| c != Ordering::Less) {
                fail("exclusiveMaximum", format!("Value is above the exclusive maximum of {m}."));
            }
        }
    }
    if let Some(m) = bound(schema, "multipleOf") {
        if !multiple_of(n, &m) {
            fail("multipleOf", format!("Value is not divisible by {m}."));
        }
    }
}

fn multiple_of(n: &Number, m: &Number) -> bool {
    if let (Some(x), Some(y)) = (n.as_i64(), m.as_i64()) {
        return y != 0 && x % y == 0;
    }
    let (Some(x), Some(y)) = (n.as_f64(), m.as_f64()) else { return true };
    if y == 0.0 {
        return true;
    }
    let q = x / y;
    q.is_finite() && (q - q.round()).abs() <= f64::EPSILON * q.abs().max(1.0) * 4.0
}

fn string<'a>(v: &Validator<'a>, node: &Node, s: &str, schema: &'a Value, out: &mut Out) {
    let len = || s.chars().count() as u64;
    if let Some(m) = schema.get("minLength").and_then(super::scalar::count) {
        if len() < m {
            out.problems.push(v.at_node(node, "minLength", format!("String is shorter than the minimum length of {m}.")));
        }
    }
    if let Some(m) = schema.get("maxLength").and_then(super::scalar::count) {
        if len() > m {
            out.problems.push(v.at_node(node, "maxLength", format!("String is longer than the maximum length of {m}.")));
        }
    }
    if let Some(p) = schema.get("pattern").and_then(Value::as_str) {
        if let Some(re) = v.regex(p) {
            if !re.is_match(s).unwrap_or(true) {
                let msg = schema
                    .get("patternErrorMessage")
                    .and_then(Value::as_str)
                    .map_or_else(|| format!("String does not match the pattern of \"{p}\"."), String::from);
                out.problems.push(v.at_node(node, "pattern", msg));
            }
        }
    }
    if v.check_formats {
        if let Some(f) = schema.get("format").and_then(Value::as_str) {
            if let Some(msg) = super::format::check(f, s) {
                out.problems.push(Problem { severity: Severity::Warning, ..v.at_node(node, "format", msg) });
            }
        }
    }
}
