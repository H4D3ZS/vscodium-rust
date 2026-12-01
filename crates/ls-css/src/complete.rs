//! Completion: context detection and dispatch.

use crate::complete_sel::{at_rule_items, selector_items};
use crate::complete_value::value_items;
use crate::data::{db, support_line};
use crate::doc::Doc;
use crate::scan::{Kind, Lang};
use crate::text::is_ident_byte;
use serde_json::{json, Value};

pub const K_FUNCTION: u32 = 3;
pub const K_VARIABLE: u32 = 6;
pub const K_CLASS: u32 = 7;
pub const K_UNIT: u32 = 11;
pub const K_VALUE: u32 = 12;
pub const K_KEYWORD: u32 = 14;
pub const K_SNIPPET: u32 = 15;
pub const K_COLOR: u32 = 16;
pub const K_PROPERTY: u32 = 10;

/// At-rules whose body holds nested rules (not declarations).
const GROUP_AT: &[&str] = &[
    "@media", "@supports", "@layer", "@container", "@scope", "@document", "@starting-style",
    "@keyframes", "@-webkit-keyframes",
];

pub struct Ctx<'a> {
    pub doc: &'a Doc,
    pub off: usize,
    /// Statement text before the cursor (since last `;`, `{` or `}`).
    pub stmt: &'a str,
    pub stmt_start: usize,
}

pub fn item(label: &str, kind: u32, detail: &str, range: Value, new_text: &str, snippet: bool) -> Value {
    let mut v = json!({
        "label": label, "kind": kind, "detail": detail,
        "textEdit": {"range": range, "newText": new_text},
    });
    if snippet {
        v["insertTextFormat"] = json!(2);
    }
    v
}

fn in_comment(text: &str, off: usize) -> bool {
    let before = &text[..off];
    match before.rfind("/*") {
        Some(p) => !before[p..].contains("*/"),
        None => false,
    }
}

pub fn completion(doc: &Doc, off: usize) -> Value {
    let off = off.min(doc.text.len());
    if in_comment(&doc.text, off) {
        return json!({"isIncomplete": false, "items": []});
    }
    let before = &doc.text[..off];
    let stmt_start = before.rfind([';', '{', '}']).map_or(0, |p| p + 1);
    let stmt = &doc.text[stmt_start..off];
    let ctx = Ctx { doc, off, stmt, stmt_start };
    let trimmed = stmt.trim_start();
    let items = if trimmed.starts_with('@') && !trimmed.contains(char::is_whitespace) && !less_var(&ctx) {
        at_rule_items(&ctx)
    } else if in_prop_context(&ctx) {
        prop_context_items(&ctx)
    } else {
        selector_items(&ctx)
    };
    json!({"isIncomplete": false, "items": items})
}

fn less_var(c: &Ctx) -> bool {
    c.doc.lang == Lang::Less && c.stmt.contains(':')
}

fn in_prop_context(c: &Ctx) -> bool {
    let path = c.doc.sheet.body_path(c.off);
    let Some(last) = path.last() else { return false };
    if last.kind == Kind::Rule {
        return true;
    }
    let name = c.doc.str(last.head).to_ascii_lowercase();
    if GROUP_AT.contains(&name.as_str()) {
        // Nested inside a rule (CSS nesting) behaves like a rule body.
        return path.iter().any(|n| n.kind == Kind::Rule) && name != "@keyframes";
    }
    true
}

pub fn word_before(text: &str, off: usize) -> usize {
    let b = text.as_bytes();
    let mut s = off;
    while s > 0 && (is_ident_byte(b[s - 1]) || b[s - 1] == b'$' || b[s - 1] == b'@') {
        s -= 1;
    }
    s
}

fn prop_context_items(c: &Ctx) -> Vec<Value> {
    let colon = c.stmt.find(':');
    let name_part = colon.map(|p| c.stmt[..p].trim()).unwrap_or("");
    let is_prop = colon.is_some()
        && !name_part.is_empty()
        && !name_part.contains(char::is_whitespace)
        && !name_part.starts_with(['&', '.', '#', '[', '>', '+', '~', '*'])
        && (name_part.starts_with("--") || name_part.starts_with('$') || name_part.starts_with('@') || db().prop(name_part).is_some());
    if is_prop {
        let value_start = c.stmt_start + colon.unwrap_or(0) + 1;
        return value_items(c, name_part, value_start);
    }
    if colon.is_some() {
        return selector_items(c);
    }
    property_items(c)
}

fn property_items(c: &Ctx) -> Vec<Value> {
    let ws = word_before(&c.doc.text, c.off);
    let mut we = c.off;
    let b = c.doc.text.as_bytes();
    while we < b.len() && is_ident_byte(b[we]) {
        we += 1;
    }
    let range = c.doc.range(ws, we);
    let needs_colon = b.get(we) != Some(&b':');
    let mut out = Vec::new();
    for p in &db().props {
        if p.flags.contains('d') && !p.flags.contains('s') && p.name.starts_with('-') {
            continue;
        }
        let text = if needs_colon { format!("{}: $0;", p.name) } else { p.name.to_string() };
        let mut it = item(p.name, K_PROPERTY, &support_line(p), range.clone(), &text, needs_colon);
        if let Some(d) = db().doc(p.name) {
            it["documentation"] = json!(d);
        }
        if p.flags.contains('d') {
            it["tags"] = json!([1]);
        }
        out.push(it);
    }
    out.extend(crate::complete_value::variable_items(c, ws, we, false));
    out.extend(crate::complete_emmet::items(c, ws));
    out
}
