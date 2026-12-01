//! Variables and custom properties: definition, references, rename.

use crate::doc::Doc;
use crate::scan::{Kind, Lang, Span};
use crate::text::is_ident_byte;
use serde_json::{json, Value};

const MAX_REFS: usize = 5000;

/// The symbol token (`$x`, Less `@x`, `--x`) under `off`.
pub fn token_at(doc: &Doc, off: usize) -> Option<Span> {
    let b = doc.text.as_bytes();
    let ok = |c: u8| is_ident_byte(c) || c == b'$' || c == b'@';
    let (mut s, mut e) = (off.min(b.len()), off.min(b.len()));
    while s > 0 && ok(b[s - 1]) {
        s -= 1;
    }
    while e < b.len() && ok(b[e]) {
        e += 1;
    }
    let tok = &doc.text[s..e];
    let valid = match tok.as_bytes().first()? {
        b'$' => doc.lang == Lang::Scss && tok.len() > 1,
        b'@' => doc.lang == Lang::Less && tok.len() > 1 && !is_less_keyword(&tok[1..]),
        b'-' => tok.starts_with("--") && tok.len() > 2,
        _ => false,
    };
    valid.then_some((s, e))
}

fn is_less_keyword(n: &str) -> bool {
    matches!(
        n,
        "media" | "import" | "charset" | "font-face" | "keyframes" | "supports" | "namespace" | "plugin"
            | "arguments" | "rest" | "page" | "container" | "layer"
    )
}

fn comment_spans(doc: &Doc) -> Vec<Span> {
    let t = doc.text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < t.len() {
        match t[i] {
            b'"' | b'\'' => {
                let q = t[i];
                i += 1;
                while i < t.len() && t[i] != q && t[i] != b'\n' {
                    i += if t[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            b'/' if t.get(i + 1) == Some(&b'*') => {
                let e = doc.text[i + 2..].find("*/").map_or(t.len(), |p| i + p + 4);
                out.push((i, e));
                i = e;
            }
            b'/' if doc.lang != Lang::Css && t.get(i + 1) == Some(&b'/') && (i == 0 || t[i - 1] != b':') => {
                let e = t[i..].iter().position(|&b| b == b'\n').map_or(t.len(), |p| i + p);
                out.push((i, e));
                i = e;
            }
            _ => i += 1,
        }
    }
    out
}

/// All occurrences of `tok` outside comments.
pub fn occurrences(doc: &Doc, tok: &str) -> Vec<Span> {
    let comments = comment_spans(doc);
    let b = doc.text.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(p) = doc.text[from..].find(tok) {
        let s = p + from;
        let e = s + tok.len();
        from = e;
        let before = s > 0 && (is_ident_byte(b[s - 1]) || b[s - 1] == b'$' || b[s - 1] == b'@');
        let after = e < b.len() && is_ident_byte(b[e]);
        let in_comment = comments.iter().any(|&(cs, ce)| s >= cs && s < ce);
        if !before && !after && !in_comment {
            out.push((s, e));
            if out.len() >= MAX_REFS {
                break;
            }
        }
    }
    out
}

fn is_definition(doc: &Doc, tok: &str, sp: Span) -> bool {
    let mut hit = false;
    doc.sheet.walk(&mut |n, _| {
        if matches!(n.kind, Kind::Var | Kind::Decl) && n.head == sp && doc.str(n.head) == tok {
            hit = true;
        }
    });
    hit
}

pub fn definition(doc: &Doc, uri: &str, off: usize) -> Vec<Value> {
    let Some(sp) = token_at(doc, off) else { return Vec::new() };
    let tok = doc.str(sp);
    occurrences(doc, tok)
        .into_iter()
        .filter(|&o| is_definition(doc, tok, o))
        .map(|o| json!({"uri": uri, "range": doc.span_range(o)}))
        .collect()
}

pub fn references(doc: &Doc, uri: &str, off: usize) -> Vec<Value> {
    let Some(sp) = token_at(doc, off) else { return Vec::new() };
    occurrences(doc, doc.str(sp))
        .into_iter()
        .map(|o| json!({"uri": uri, "range": doc.span_range(o)}))
        .collect()
}

pub fn prepare_rename(doc: &Doc, off: usize) -> Value {
    match token_at(doc, off) {
        Some(sp) => json!({"range": doc.span_range(sp), "placeholder": doc.str(sp)}),
        None => Value::Null,
    }
}

pub fn rename(doc: &Doc, uri: &str, off: usize, new_name: &str) -> Result<Value, String> {
    let sp = token_at(doc, off).ok_or("Nothing to rename here")?;
    let tok = doc.str(sp);
    let prefix_len = if tok.starts_with("--") { 2 } else { 1 };
    let prefix = &tok[..prefix_len];
    let bare = new_name.strip_prefix(prefix).unwrap_or(new_name);
    if bare.is_empty() || !bare.bytes().all(is_ident_byte) {
        return Err(format!("'{new_name}' is not a valid name"));
    }
    let new_text = format!("{prefix}{bare}");
    let edits: Vec<Value> = occurrences(doc, tok)
        .into_iter()
        .map(|o| json!({"range": doc.span_range(o), "newText": new_text}))
        .collect();
    Ok(json!({"changes": {uri: edits}}))
}
