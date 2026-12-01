//! Basic formatter: re-indents lines by element nesting. Raw text
//! (`pre`, `textarea`, `script`, `style`), comments and multi-line attribute
//! values are left untouched. Does not rewrap or reorder anything.

use crate::doc::HtmlDoc;
use serde_json::{json, Value};

pub fn formatting(doc: &HtmlDoc, opts: &Value) -> Value {
    let tab = opts["tabSize"].as_u64().unwrap_or(2).clamp(1, 16) as usize;
    let indent = if opts["insertSpaces"].as_bool().unwrap_or(true) { " ".repeat(tab) } else { "\t".into() };
    let out = format_text(doc, &indent);
    if out == doc.text {
        return json!([]);
    }
    json!([{"range": doc.range(0, doc.text.len()), "newText": out}])
}

fn line_starts(text: &str) -> Vec<usize> {
    let mut v = vec![0];
    v.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    v
}

pub fn format_text(doc: &HtmlDoc, indent: &str) -> String {
    let text = &doc.text;
    let starts = line_starts(text);
    let n = starts.len();
    let line_of = |off: usize| starts.partition_point(|&s| s <= off) - 1;
    let mut diff = vec![0i32; n + 1];
    let mut protect = vec![false; n];
    let protect_inside = |s: usize, e: usize, protect: &mut Vec<bool>| {
        let lo = starts.partition_point(|&x| x <= s);
        let hi = starts.partition_point(|&x| x < e);
        for p in protect.iter_mut().take(hi).skip(lo) {
            *p = true;
        }
    };
    doc.parsed.walk(&mut |el, _| {
        let sl = line_of(el.start);
        let last = match &el.end_tag {
            Some(t) => {
                let cl = line_of(t.start);
                let at_start = text[starts[cl]..t.start].trim().is_empty();
                if at_start { cl.saturating_sub(1) } else { cl }
            }
            None => line_of(el.start_tag_end.saturating_sub(1)),
        };
        if el.name != "html" && last > sl {
            diff[sl + 1] += 1;
            diff[last + 1] -= 1;
        }
        if matches!(el.name.as_str(), "pre" | "textarea") {
            protect_inside(el.start_tag_end, el.end_tag.as_ref().map_or(el.end, |t| t.end), &mut protect);
        }
        if let Some((rs, re)) = el.raw {
            protect_inside(rs, re, &mut protect);
        }
        for a in &el.attrs {
            if let Some((vs, ve)) = a.value {
                protect_inside(vs, ve, &mut protect);
            }
        }
    });
    for &(s, e) in &doc.parsed.comments {
        protect_inside(s, e, &mut protect);
    }
    render(text, &starts, &diff, &protect, indent)
}

fn render(text: &str, starts: &[usize], diff: &[i32], protect: &[bool], indent: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let mut depth = 0i32;
    let mut blank_run = 0;
    for (l, &s) in starts.iter().enumerate() {
        depth += diff[l];
        let e = starts.get(l + 1).map_or(text.len(), |&n| n - 1);
        let raw = text[s..e].trim_end_matches('\r');
        if protect[l] {
            out.push_str(raw);
            out.push('\n');
            blank_run = 0;
            continue;
        }
        let t = raw.trim();
        if t.is_empty() {
            blank_run += 1;
            if blank_run == 1 && l + 1 < starts.len() {
                out.push('\n');
            }
            continue;
        }
        blank_run = 0;
        out.push_str(&indent.repeat(depth.max(0) as usize));
        out.push_str(t);
        out.push('\n');
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}
