//! Linked editing (matching tag rename) and auto-close insertion.

use crate::doc::HtmlDoc;
use crate::hover::tag_at;
use crate::parse::is_void;
use serde_json::{json, Value};

pub fn linked_editing_ranges(doc: &HtmlDoc, off: usize) -> Value {
    let Some(el) = tag_at(doc, off) else { return Value::Null };
    let Some(end) = &el.end_tag else { return Value::Null };
    let on = |s: (usize, usize)| off >= s.0 && off <= s.1;
    if !(on(el.name_span) || on(end.name)) {
        return Value::Null;
    }
    json!({
        "ranges": [doc.span_range(el.name_span), doc.span_range(end.name)],
        "wordPattern": "[a-zA-Z][-a-zA-Z0-9:._]*",
    })
}

/// `html/autoInsert`: snippet text to insert after typing `>` or `</`.
pub fn auto_insert(doc: &HtmlDoc, off: usize, kind: &str) -> Value {
    if kind != "autoClose" || off == 0 || off > doc.text.len() {
        return Value::Null;
    }
    let b = doc.text.as_bytes();
    match b[off - 1] {
        b'>' if off >= 2 && b[off - 2] != b'/' => close_after_gt(doc, off),
        b'/' if off >= 2 && b[off - 2] == b'<' => close_enclosing(doc, off - 2),
        _ => Value::Null,
    }
}

fn close_after_gt(doc: &HtmlDoc, off: usize) -> Value {
    let Some(lt) = doc.text[..off - 1].rfind('<') else { return Value::Null };
    if doc.text[lt..off - 1].contains('>') {
        return Value::Null;
    }
    let mut found = None;
    doc.parsed.walk(&mut |e, _| {
        if e.start == lt {
            found = Some(e);
        }
    });
    match found {
        Some(e) if e.end_tag.is_none() && !is_void(&e.name) && e.raw.is_none() && !e.self_closing => {
            json!(format!("$0</{}>", e.name))
        }
        _ => Value::Null,
    }
}

fn close_enclosing(doc: &HtmlDoc, lt: usize) -> Value {
    let open = doc.ancestors(lt).into_iter().rev().find(|e| e.end_tag.is_none() && !is_void(&e.name));
    match open {
        Some(e) => json!(format!("{}>", e.name)),
        None => Value::Null,
    }
}
