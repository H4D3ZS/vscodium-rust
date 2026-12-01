//! Applicators: `$ref` family, allOf / anyOf / oneOf / not, if-then-else.

use super::{DynScope, Out, Scope, Validator, MAX_REF_DEPTH};
use crate::ast::Node;
use serde_json::Value;
use std::rc::Rc;

pub(super) fn check<'a>(v: &Validator<'a>, node: &Node, schema: &'a Value, sc: &Scope, out: &mut Out) {
    if let Some(r) = schema.get("$dynamicRef").and_then(Value::as_str) {
        v.apply_ref(node, r, sc, out, true);
    }
    if let Some(r) = schema.get("$recursiveRef").and_then(Value::as_str) {
        v.apply_recursive(node, r, sc, out);
    }
    if let Some(list) = schema.get("allOf").and_then(Value::as_array) {
        for s in list {
            let o = v.validate(node, s, sc);
            out.merge(o);
        }
    }
    if let Some(list) = schema.get("anyOf").and_then(Value::as_array) {
        any_of(v, node, list, sc, out);
    }
    if let Some(list) = schema.get("oneOf").and_then(Value::as_array) {
        one_of(v, node, list, sc, out);
    }
    if let Some(s) = schema.get("not") {
        if v.validate(node, s, sc).ok() {
            out.problems.push(v.at_node(node, "not", "Matches a schema that is not allowed.".into()));
        }
    }
    if let Some(cond) = schema.get("if") {
        let o = v.validate(node, cond, sc);
        let branch = if o.ok() { "then" } else { "else" };
        if o.ok() {
            out.merge_annotations(o);
        }
        if let Some(s) = schema.get(branch) {
            let b = v.validate(node, s, sc);
            out.merge(b);
        }
    }
}

fn any_of<'a>(v: &Validator<'a>, node: &Node, list: &'a [Value], sc: &Scope, out: &mut Out) {
    let mut failed = Vec::new();
    let mut matched = false;
    for s in list {
        let o = v.validate(node, s, sc);
        if o.ok() {
            matched = true;
            out.merge_annotations(o);
            if !v.need_all() {
                return;
            }
        } else {
            failed.push(o);
        }
    }
    if !matched {
        if let Some(b) = best(failed, node) {
            out.problems.extend(b.problems);
        }
    }
}

fn one_of<'a>(v: &Validator<'a>, node: &Node, list: &'a [Value], sc: &Scope, out: &mut Out) {
    let mut failed = Vec::new();
    let mut valid = 0;
    for s in list {
        let o = v.validate(node, s, sc);
        if o.ok() {
            valid += 1;
            out.merge_annotations(o);
            if valid > 1 && !v.need_all() {
                break;
            }
        } else {
            failed.push(o);
        }
    }
    if valid > 1 {
        out.problems.push(v.at_node(node, "oneOf", "Matches multiple schemas when only one must validate.".into()));
    } else if valid == 0 {
        if let Some(b) = best(failed, node) {
            out.problems.extend(b.problems);
        }
    }
}

/// Alternative whose failure is closest to a match: right type first, then fewest problems.
fn best(outs: Vec<Out>, node: &Node) -> Option<Out> {
    let key = |o: &Out| {
        let wrong_type = o.problems.iter().any(|p| p.code == "type" && p.start == node.start && p.end == node.end);
        (wrong_type, o.problems.len())
    };
    outs.into_iter().min_by_key(|o| key(o))
}

impl<'a> Validator<'a> {
    pub(crate) fn apply_ref(&self, node: &Node, r: &str, sc: &Scope, out: &mut Out, dynamic: bool) {
        if sc.depth >= MAX_REF_DEPTH {
            return;
        }
        let Some(res) = self.reg.resolve(&sc.base, r) else { return };
        let mut target = res.schema;
        let mut base: Rc<str> = Rc::from(res.base.as_str());
        let anchored = res.anchor.as_deref().filter(|a| target.get("$dynamicAnchor").and_then(Value::as_str) == Some(a));
        if let (true, Some(name)) = (dynamic, anchored) {
            for b in dyn_bases(sc).iter().rev() {
                let found = self.reg.resolve(b, &format!("#{name}"));
                if let Some(f) = found.filter(|f| f.schema.get("$dynamicAnchor").and_then(Value::as_str) == Some(name)) {
                    target = f.schema;
                    base = Rc::from(f.base.as_str());
                    break;
                }
            }
        }
        self.enter(node, target, base, sc, out);
    }

    pub(crate) fn apply_recursive(&self, node: &Node, r: &str, sc: &Scope, out: &mut Out) {
        if sc.depth >= MAX_REF_DEPTH {
            return;
        }
        let Some(res) = self.reg.resolve(&sc.base, r) else { return };
        let mut target = res.schema;
        let mut base: Rc<str> = Rc::from(res.base.as_str());
        let is_rec = |s: &Value| s.get("$recursiveAnchor").and_then(Value::as_bool) == Some(true);
        if is_rec(target) {
            for b in dyn_bases(sc).iter().rev() {
                if let Some(f) = self.reg.resolve(b, "#").filter(|f| is_rec(f.schema)) {
                    target = f.schema;
                    base = Rc::from(f.base.as_str());
                    break;
                }
            }
        }
        self.enter(node, target, base, sc, out);
    }

    fn enter(&self, node: &Node, target: &'a Value, base: Rc<str>, sc: &Scope, out: &mut Out) {
        let mut s2 = sc.clone();
        s2.depth += 1;
        if target.get(sc.dialect.id_keyword()).is_none() {
            s2.dynamic = Some(Rc::new(DynScope { base: base.clone(), parent: sc.dynamic.clone() }));
        }
        s2.base = base;
        let o = self.validate(node, target, &s2);
        out.merge(o);
    }
}

/// Dynamic-scope resource bases, innermost first.
fn dyn_bases(sc: &Scope) -> Vec<Rc<str>> {
    let mut v = Vec::new();
    let mut cur = sc.dynamic.clone();
    while let Some(d) = cur {
        v.push(d.base.clone());
        cur = d.parent.clone();
    }
    v
}
