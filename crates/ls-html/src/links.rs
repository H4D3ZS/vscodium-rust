//! Document links from URL-valued attributes (and `url()` in `<style>`).

use crate::doc::HtmlDoc;
use ls_css::links::resolve_uri;
use serde_json::{json, Value};

const URL_ATTRS: &[&str] = &[
    "href", "src", "action", "poster", "cite", "data", "formaction", "background", "manifest", "longdesc",
];
const SKIP_PREFIX: &[&str] = &["#", "javascript:", "mailto:", "tel:", "data:", "sms:", "about:", "blob:", "{{", "<%", "${"];

pub fn document_links(doc: &HtmlDoc, uri: &str) -> Vec<Value> {
    let mut out = Vec::new();
    doc.parsed.walk(&mut |el, _| {
        for a in &el.attrs {
            let name = doc.str(a.name).to_ascii_lowercase();
            let Some(v) = a.value else { continue };
            let raw = doc.str(v);
            let t = raw.trim();
            if !URL_ATTRS.contains(&name.as_str()) || t.is_empty() || SKIP_PREFIX.iter().any(|p| t.starts_with(p)) {
                continue;
            }
            if out.len() < 5000 {
                let lead = raw.len() - raw.trim_start().len();
                let range = doc.range(v.0 + lead, v.0 + lead + t.len());
                out.push(json!({"range": range, "target": resolve_uri(uri, t)}));
            }
        }
    });
    if let Some(css) = &doc.css {
        out.extend(ls_css::links::document_links(css, uri));
    }
    out
}
