//! Embedded language regions (`<style>`, `<script>`).
//!
//! `<style>` content is handled in-process by `ls-css` through a virtual
//! document of identical length. `<script>` regions are only exposed: the
//! TypeScript server owns them.

use crate::parse::{Element, Parsed, Span};
use ls_css::doc::Doc as CssDoc;
use ls_css::scan::Lang;
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub language: &'static str,
    pub span: Span,
}

fn attr_value<'a>(el: &Element, text: &'a str, name: &str) -> Option<&'a str> {
    el.attrs.iter().find(|a| text[a.name.0..a.name.1].eq_ignore_ascii_case(name)).map(|a| {
        a.value.map_or("", |(s, e)| &text[s..e])
    })
}

fn classify(el: &Element, text: &str) -> Option<&'static str> {
    let ty = attr_value(el, text, "type").map(|t| t.trim().to_ascii_lowercase());
    match (el.name.as_str(), ty.as_deref()) {
        ("style", None | Some("" | "text/css")) => Some("css"),
        ("script", None | Some("" | "module" | "text/javascript" | "application/javascript" | "text/babel")) => {
            Some("javascript")
        }
        ("script", Some("text/typescript" | "application/typescript" | "lang=ts")) => Some("typescript"),
        ("script", Some(t)) if t.ends_with("json") || t == "importmap" || t == "speculationrules" => Some("json"),
        _ => None,
    }
}

pub fn regions(parsed: &Parsed, text: &str) -> Vec<Region> {
    let mut out = Vec::new();
    parsed.walk(&mut |el, _| {
        if let (Some(span), true) = (el.raw, out.len() < 10_000) {
            if let Some(language) = classify(el, text) {
                out.push(Region { language, span });
            }
        }
    });
    out
}

/// Blank everything outside CSS regions (keeping byte offsets and newlines).
pub fn style_doc(text: &str, regions: &[Region]) -> Option<CssDoc> {
    let css: Vec<&Region> = regions.iter().filter(|r| r.language == "css").collect();
    if css.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for r in css {
        blank(&text[pos..r.span.0], &mut out);
        out.push_str(&text[r.span.0..r.span.1]);
        pos = r.span.1;
    }
    blank(&text[pos..], &mut out);
    Some(CssDoc::new(out, Lang::Css))
}

fn blank(s: &str, out: &mut String) {
    for ch in s.chars() {
        if ch == '\n' || ch == '\r' {
            out.push(ch);
        } else {
            out.extend(std::iter::repeat_n(' ', ch.len_utf8()));
        }
    }
}

/// Payload of the custom `html/embeddedRegions` request.
pub fn regions_json(doc: &crate::doc::HtmlDoc) -> Value {
    let list: Vec<Value> = doc
        .regions
        .iter()
        .map(|r| {
            json!({
                "languageId": r.language,
                "range": doc.span_range(r.span),
                "start": r.span.0,
                "end": r.span.1,
            })
        })
        .collect();
    json!(list)
}
