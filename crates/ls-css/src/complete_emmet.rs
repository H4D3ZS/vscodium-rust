//! CSS Emmet abbreviations offered as snippet completions.

use crate::complete::{item, Ctx, K_SNIPPET};
use crate::emmet_css::{expand_css, extract_css_abbreviation};
use serde_json::{json, Value};

pub fn items(c: &Ctx, _word_start: usize) -> Vec<Value> {
    let line_start = c.doc.text[..c.off].rfind('\n').map_or(0, |p| p + 1);
    let line = &c.doc.text[line_start..c.off];
    let Some((rel, abbr)) = extract_css_abbreviation(line) else { return Vec::new() };
    let Some(expansion) = expand_css(abbr, true) else { return Vec::new() };
    let start = line_start + rel;
    let range = c.doc.range(start, c.off);
    let mut it = item(abbr, K_SNIPPET, "Emmet abbreviation", range, &expansion, true);
    it["documentation"] = json!(expansion.replace("${1}", "").replace("$0", ""));
    it["sortText"] = json!("0");
    vec![it]
}
