//! Completion: tags, end tags, attributes, values, Emmet.

use crate::ctx::{context, existing_attrs, tag_start, Ctx};
use crate::data::{db, is_boolean, support_line, EVENTS};
use crate::doc::HtmlDoc;
use crate::emmet::{expand_html, extract_abbreviation, Options};
use crate::parse::is_void;
use serde_json::{json, Value};

const K_PROPERTY: u32 = 10;
const K_VALUE: u32 = 12;
const K_SNIPPET: u32 = 15;
const EXTRA_GLOBAL: &[&str] = &["role", "itemid", "itemprop", "itemref", "itemscope", "itemtype"];

fn item(label: &str, kind: u32, detail: &str, range: Value, text: &str, snippet: bool) -> Value {
    let mut v = json!({"label": label, "kind": kind, "detail": detail, "textEdit": {"range": range, "newText": text}});
    if snippet {
        v["insertTextFormat"] = json!(2);
    }
    v
}

fn word_end(text: &str, off: usize) -> usize {
    let b = text.as_bytes();
    let mut e = off;
    while e < b.len() && (b[e].is_ascii_alphanumeric() || matches!(b[e], b'-' | b':' | b'_' | b'.')) {
        e += 1;
    }
    e
}

pub fn completion(doc: &HtmlDoc, off: usize) -> Value {
    let off = off.min(doc.text.len());
    if doc.parsed.comments.iter().any(|&(s, e)| off > s + 3 && off < e) || doc.region_at(off, "javascript").is_some() {
        return json!({"isIncomplete": false, "items": []});
    }
    let items = match context(&doc.text, off) {
        Ctx::TagName { start } => tag_items(doc, start, off),
        Ctx::EndTagName { start } => end_tag_items(doc, start, off),
        Ctx::AttrName { tag, start } => attr_items(doc, &tag, start, off),
        Ctx::AttrValue { tag, attr, start, quoted } => value_items(doc, (&tag, &attr), start, off, quoted),
        Ctx::Text => text_items(doc, off),
    };
    json!({"isIncomplete": false, "items": items})
}

fn tag_items(doc: &HtmlDoc, start: usize, off: usize) -> Vec<Value> {
    let end = word_end(&doc.text, off);
    let range = doc.range(start, end);
    let has_gt = doc.text.as_bytes().get(end) == Some(&b'>');
    db().elements
        .iter()
        .map(|e| {
            let void = is_void(e.name);
            let (text, snip) = if void || has_gt { (e.name.to_string(), false) } else { (format!("{0}>$0</{0}>", e.name), true) };
            let mut it = item(e.name, K_PROPERTY, db().element_doc(e.name).unwrap_or(""), range.clone(), &text, snip);
            it["documentation"] = json!(support_line(e.support));
            if e.flags.contains('d') {
                it["tags"] = json!([1]);
            }
            it
        })
        .collect()
}

fn end_tag_items(doc: &HtmlDoc, start: usize, off: usize) -> Vec<Value> {
    let end = word_end(&doc.text, off);
    let range = doc.range(start, end);
    let has_gt = doc.text.as_bytes().get(end) == Some(&b'>');
    let lt = start - 2;
    let open: Vec<_> = doc
        .ancestors(lt)
        .into_iter()
        .filter(|e| e.end_tag.is_none() && !is_void(&e.name))
        .collect();
    open.iter()
        .rev()
        .enumerate()
        .map(|(i, e)| {
            let text = if has_gt { e.name.clone() } else { format!("{}>", e.name) };
            let mut it = item(&e.name, K_PROPERTY, "close tag", range.clone(), &text, false);
            it["sortText"] = json!(format!("{i:03}"));
            it
        })
        .collect()
}

fn attr_items(doc: &HtmlDoc, tag: &str, start: usize, off: usize) -> Vec<Value> {
    let lt = tag_start(&doc.text, off).unwrap_or(0);
    let have = existing_attrs(&doc.text, lt, start.max(lt));
    let end = word_end(&doc.text, off);
    let range = doc.range(start, end);
    let after_eq = doc.text.as_bytes().get(end) == Some(&b'=');
    let mut names: Vec<&str> = db().element(tag).map(|e| e.attrs.clone()).unwrap_or_default();
    names.extend(db().globals.iter().map(|(n, _)| *n));
    names.extend(EXTRA_GLOBAL);
    names.extend(EVENTS);
    names.sort_unstable();
    names.dedup();
    names
        .into_iter()
        .filter(|n| !have.iter().any(|h| h == n))
        .map(|n| {
            let (text, snip) = if is_boolean(n) || after_eq { (n.to_string(), false) } else { (format!("{n}=\"$1\""), true) };
            let mut it = item(n, K_PROPERTY, db().attr_doc(tag, n).unwrap_or(""), range.clone(), &text, snip);
            if let Some(s) = db().attr_support(tag, n) {
                it["documentation"] = json!(support_line(s));
            }
            if snip {
                it["command"] = json!({"title": "Suggest", "command": "editor.action.triggerSuggest"});
            }
            it
        })
        .collect()
}

fn value_items(doc: &HtmlDoc, (tag, attr): (&str, &str), start: usize, off: usize, quoted: bool) -> Vec<Value> {
    let mut end = off;
    let b = doc.text.as_bytes();
    while end < b.len() && !b[end].is_ascii_whitespace() && !matches!(b[end], b'"' | b'\'' | b'>' | b'<') {
        end += 1;
    }
    let range = doc.range(start, end);
    db().attr_values(tag, attr)
        .iter()
        .map(|v| {
            let text = if quoted { v.to_string() } else { format!("\"{v}\"") };
            item(v, K_VALUE, "", range.clone(), &text, false)
        })
        .collect()
}

fn text_items(doc: &HtmlDoc, off: usize) -> Vec<Value> {
    let line_start = doc.text[..off].rfind('\n').map_or(0, |p| p + 1);
    let line = &doc.text[line_start..off];
    let Some((rel, abbr)) = extract_abbreviation(line) else { return Vec::new() };
    let Ok(expansion) = expand_html(abbr, &Options::default()) else { return Vec::new() };
    let range = doc.range(line_start + rel, off);
    let plain = expand_html(abbr, &Options { snippet_stops: false, ..Options::default() }).unwrap_or_default();
    let mut it = item(abbr, K_SNIPPET, "Emmet Abbreviation", range, &expansion, true);
    it["documentation"] = json!(plain);
    it["sortText"] = json!("0");
    it["filterText"] = json!(abbr);
    vec![it]
}
