//! Hover for tags and attributes.

use crate::data::{db, support_line};
use crate::doc::HtmlDoc;
use crate::parse::Element;
use serde_json::{json, Value};

const MDN: &str = "https://developer.mozilla.org/docs/Web/HTML";

/// Innermost element whose start/end tag text (not content) contains `off`.
pub fn tag_at(doc: &HtmlDoc, off: usize) -> Option<&Element> {
    let mut level = &doc.parsed.roots;
    loop {
        let e = level.iter().find(|e| off >= e.start && off <= e.end)?;
        let in_start = off <= e.start_tag_end;
        let in_end = e.end_tag.as_ref().is_some_and(|t| off >= t.start && off <= t.end);
        if in_start || in_end {
            return Some(e);
        }
        level = &e.children;
    }
}

pub fn hover(doc: &HtmlDoc, off: usize) -> Value {
    let Some(el) = tag_at(doc, off) else { return Value::Null };
    let on_name = |s: usize, e: usize| off >= s && off <= e;
    if on_name(el.name_span.0, el.name_span.1) || el.end_tag.as_ref().is_some_and(|t| on_name(t.name.0, t.name.1)) {
        let r = if on_name(el.name_span.0, el.name_span.1) { el.name_span } else { el.end_tag.as_ref().map_or(el.name_span, |t| t.name) };
        return tag_hover(doc, el, r);
    }
    for a in &el.attrs {
        if on_name(a.name.0, a.name.1) {
            return attr_hover(doc, el, doc.str(a.name), a.name);
        }
    }
    Value::Null
}

fn markdown(doc: &HtmlDoc, md: String, r: (usize, usize)) -> Value {
    json!({"contents": {"kind": "markdown", "value": md}, "range": doc.span_range(r)})
}

fn tag_hover(doc: &HtmlDoc, el: &Element, r: (usize, usize)) -> Value {
    let Some(data) = db().element(&el.name) else { return Value::Null };
    let mut md = format!("**&lt;{}&gt;**", el.name);
    if data.flags.contains('d') {
        md.push_str(" (deprecated)");
    } else if data.flags.contains('x') {
        md.push_str(" (experimental)");
    }
    md.push_str("\n\n");
    if let Some(d) = db().element_doc(&el.name) {
        md.push_str(d);
        md.push_str("\n\n");
    }
    md.push_str(&format!("Browser support: {}\n\n[MDN Reference]({MDN}/Reference/Elements/{})", support_line(data.support), el.name));
    markdown(doc, md, r)
}

fn attr_hover(doc: &HtmlDoc, el: &Element, name: &str, r: (usize, usize)) -> Value {
    let lower = name.to_ascii_lowercase();
    let known = db().is_known_attr(&el.name, &lower);
    if !known {
        return Value::Null;
    }
    let mut md = format!("**{lower}**\n\n");
    if let Some(d) = db().attr_doc(&el.name, &lower) {
        md.push_str(d);
        md.push_str("\n\n");
    }
    if let Some(s) = db().attr_support(&el.name, &lower) {
        md.push_str(&format!("Browser support: {}\n\n", support_line(s)));
    }
    let own = db().element(&el.name).is_some_and(|e| e.attrs.contains(&lower.as_str()));
    let link = if own {
        format!("{MDN}/Reference/Elements/{}#{lower}", el.name)
    } else {
        format!("{MDN}/Reference/Global_attributes/{lower}")
    };
    md.push_str(&format!("[MDN Reference]({link})"));
    markdown(doc, md, r)
}
