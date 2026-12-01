//! Basic diagnostics: structure, duplicate attributes/ids, deprecated elements.

use crate::data::db;
use crate::doc::HtmlDoc;
use crate::parse::{is_void, Element};
use serde_json::{json, Value};
use std::collections::HashMap;

const MAX_DIAGS: usize = 500;
const OPTIONAL_END: &[&str] = &[
    "html", "head", "body", "li", "dt", "dd", "p", "rt", "rp", "optgroup", "option", "colgroup", "caption",
    "thead", "tbody", "tfoot", "tr", "td", "th",
];

fn make(doc: &HtmlDoc, sp: (usize, usize), sev: u8, code: &str, msg: String) -> Value {
    json!({"range": doc.span_range(sp), "severity": sev, "code": code, "source": "html", "message": msg})
}

pub fn diagnostics(doc: &HtmlDoc) -> Vec<Value> {
    let mut out = Vec::new();
    for e in &doc.parsed.errors {
        let code = if e.message.starts_with("Unterminated") { "unterminatedTag" } else { "unexpectedEndTag" };
        out.push(make(doc, e.span, 1, code, e.message.clone()));
    }
    let mut ids: HashMap<&str, usize> = HashMap::new();
    doc.parsed.walk(&mut |el, _| {
        if out.len() < MAX_DIAGS {
            element_checks(doc, el, &mut ids, &mut out);
        }
    });
    if let Some(css) = &doc.css {
        out.extend(ls_css::diag::diagnostics(css));
    }
    out.truncate(MAX_DIAGS);
    out
}

fn element_checks<'a>(doc: &'a HtmlDoc, el: &Element, ids: &mut HashMap<&'a str, usize>, out: &mut Vec<Value>) {
    let unclosed = el.end_tag.is_none() && el.tag_closed && !is_void(&el.name) && !el.self_closing;
    if unclosed && !OPTIONAL_END.contains(&el.name.as_str()) && !el.name.contains(':') {
        let msg = format!("Element <{}> is not closed", el.name);
        out.push(make(doc, el.name_span, 2, "unclosedElement", msg));
    }
    if db().element(&el.name).is_some_and(|d| d.flags.contains('d')) {
        let mut d = make(doc, el.name_span, 4, "deprecated", format!("<{}> is deprecated", el.name));
        d["tags"] = json!([2]);
        out.push(d);
    }
    let mut seen: Vec<String> = Vec::new();
    for a in &el.attrs {
        let name = doc.str(a.name).to_ascii_lowercase();
        if seen.contains(&name) {
            out.push(make(doc, a.name, 2, "duplicateAttribute", format!("Duplicate attribute '{name}'")));
        }
        if name == "id" {
            if let Some(v) = a.value {
                let id = doc.str(v);
                if !id.is_empty() && ids.insert(id, v.0).is_some() {
                    out.push(make(doc, v, 2, "duplicateId", format!("Duplicate id '{id}'")));
                }
            }
        }
        seen.push(name);
    }
}
