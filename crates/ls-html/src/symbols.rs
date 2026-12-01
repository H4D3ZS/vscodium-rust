//! Document symbols and folding ranges.

use crate::doc::HtmlDoc;
use crate::parse::Element;
use serde_json::{json, Value};

const FIELD: u32 = 8;
const MAX_SYMBOLS: usize = 20_000;

fn attr<'a>(doc: &'a HtmlDoc, el: &Element, name: &str) -> Option<&'a str> {
    el.attrs
        .iter()
        .find(|a| doc.str(a.name).eq_ignore_ascii_case(name))
        .and_then(|a| a.value)
        .map(|v| doc.str(v))
}

fn label(doc: &HtmlDoc, el: &Element) -> String {
    let mut s = el.name.clone();
    if let Some(id) = attr(doc, el, "id") {
        s.push('#');
        s.push_str(id.trim());
    }
    if let Some(c) = attr(doc, el, "class") {
        for cls in c.split_whitespace().take(6) {
            s.push('.');
            s.push_str(cls);
        }
    }
    s
}

fn symbol(doc: &HtmlDoc, el: &Element, budget: &mut usize) -> Option<Value> {
    if *budget == 0 {
        return None;
    }
    *budget -= 1;
    let kids: Vec<Value> = el.children.iter().filter_map(|c| symbol(doc, c, budget)).collect();
    Some(json!({
        "name": label(doc, el), "kind": FIELD,
        "range": doc.range(el.start, el.end),
        "selectionRange": doc.span_range(el.name_span),
        "children": kids,
    }))
}

pub fn document_symbols(doc: &HtmlDoc) -> Vec<Value> {
    let mut budget = MAX_SYMBOLS;
    doc.parsed.roots.iter().filter_map(|e| symbol(doc, e, &mut budget)).collect()
}

pub fn folding_ranges(doc: &HtmlDoc) -> Vec<Value> {
    let mut out = Vec::new();
    doc.parsed.walk(&mut |el, _| {
        if out.len() >= 20_000 {
            return;
        }
        let sl = doc.li.line_of(el.start);
        let close = el.end_tag.as_ref().map_or(el.end, |t| t.start);
        let el_line = doc.li.line_of(close);
        // Fold from the start tag line to the line before the end tag.
        let end = if el.end_tag.is_some() { el_line.saturating_sub(1) } else { el_line };
        if end > sl {
            out.push(json!({"startLine": sl, "endLine": end}));
        }
    });
    for &(s, e) in &doc.parsed.comments {
        let (sl, el) = (doc.li.line_of(s), doc.li.line_of(e.saturating_sub(1)));
        if el > sl {
            out.push(json!({"startLine": sl, "endLine": el, "kind": "comment"}));
        }
    }
    if let Some(css) = &doc.css {
        out.extend(ls_css::fold::folding_ranges(css));
    }
    out.sort_by_key(|v| (v["startLine"].as_u64(), v["endLine"].as_u64()));
    out.dedup();
    out
}
