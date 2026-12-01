//! Folding ranges: braces, multi-line comments, `#region` markers.

use crate::doc::Doc;
use crate::scan::Lang;
use serde_json::{json, Value};

const MAX_RANGES: usize = 20_000;

pub fn folding_ranges(doc: &Doc) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    doc.sheet.walk(&mut |n, _| {
        if let (Some((open, close)), true) = (n.body, out.len() < MAX_RANGES) {
            let sl = doc.li.line_of(open.saturating_sub(1));
            let el = doc.li.line_of(close);
            let el = if n.closed { el.saturating_sub(1) } else { el };
            if el > sl {
                out.push(json!({"startLine": sl, "endLine": el}));
            }
        }
    });
    comment_ranges(doc, &mut out);
    out.sort_by_key(|v| (v["startLine"].as_u64(), v["endLine"].as_u64()));
    out
}

fn comment_ranges(doc: &Doc, out: &mut Vec<Value>) {
    let t = doc.text.as_bytes();
    let line_comments = doc.lang != Lang::Css;
    let mut regions: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < t.len() && out.len() < MAX_RANGES {
        match t[i] {
            b'"' | b'\'' => i = skip_string(t, i),
            b'/' if t.get(i + 1) == Some(&b'*') => {
                let end = doc.text[i + 2..].find("*/").map_or(t.len(), |p| i + 2 + p + 2);
                let (sl, el) = (doc.li.line_of(i), doc.li.line_of(end.saturating_sub(1)));
                if el > sl {
                    out.push(json!({"startLine": sl, "endLine": el, "kind": "comment"}));
                }
                region_marker(doc, i, end, &mut regions, out);
                i = end;
            }
            b'/' if line_comments && t.get(i + 1) == Some(&b'/') && (i == 0 || t[i - 1] != b':') => {
                let end = t[i..].iter().position(|&b| b == b'\n').map_or(t.len(), |p| i + p);
                region_marker(doc, i, end, &mut regions, out);
                i = end;
            }
            _ => i += 1,
        }
    }
}

fn region_marker(doc: &Doc, s: usize, e: usize, stack: &mut Vec<usize>, out: &mut Vec<Value>) {
    let body = doc.text[s..e].trim_start_matches(['/', '*', ' ']).trim_end_matches(['*', '/', ' ']);
    let line = doc.li.line_of(s);
    if body.starts_with("#region") || body.starts_with("region") && body.contains("#") {
        stack.push(line);
    } else if body.starts_with("#endregion") {
        if let Some(sl) = stack.pop() {
            if line > sl {
                out.push(json!({"startLine": sl, "endLine": line, "kind": "region"}));
            }
        }
    }
}

fn skip_string(t: &[u8], i: usize) -> usize {
    let q = t[i];
    let mut j = i + 1;
    while j < t.len() && t[j] != q && t[j] != b'\n' {
        j += if t[j] == b'\\' { 2 } else { 1 };
    }
    j + 1
}
