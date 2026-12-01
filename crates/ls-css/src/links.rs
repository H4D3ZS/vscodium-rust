//! Document links (`@import`, `@use`, `@forward`, `url()`) and import definitions.

use crate::doc::Doc;
use crate::scan::{Kind, Span};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const MAX_LINKS: usize = 5000;

/// (span of the path text, is an import-like at-rule).
fn link_spans(doc: &Doc) -> Vec<(Span, bool)> {
    let mut out: Vec<(Span, bool)> = Vec::new();
    doc.sheet.walk(&mut |n, _| {
        if out.len() >= MAX_LINKS {
            return;
        }
        let import = n.kind == Kind::AtRule && matches!(doc.str(n.head), "@import" | "@use" | "@forward");
        let (vs, ve) = n.value;
        if !matches!(n.kind, Kind::AtRule | Kind::Decl | Kind::Var) || vs >= ve {
            return;
        }
        let v = &doc.text[vs..ve];
        let mut i = 0;
        while i < v.len() && out.len() < MAX_LINKS {
            match first_ref(&v[i..], import && i == 0) {
                Some((s, e, adv)) => {
                    out.push(((vs + i + s, vs + i + e), import));
                    i += adv;
                }
                None => break,
            }
        }
    });
    out
}

/// Find the next `url(..)` or (for imports) leading string. Returns
/// (start, end, advance) relative to `v`.
fn first_ref(v: &str, leading_string: bool) -> Option<(usize, usize, usize)> {
    let url = v.to_ascii_lowercase().find("url(");
    let q = if leading_string { v.find(['"', '\'']) } else { None };
    match (url, q) {
        (_, Some(qs)) if url.is_none_or(|u| qs < u) => {
            let quote = v.as_bytes()[qs] as char;
            let end = v[qs + 1..].find(quote)? + qs + 1;
            Some((qs + 1, end, end + 1))
        }
        (Some(u), _) => {
            let rest = &v[u + 4..];
            let close = rest.find(')')?;
            let inner = rest[..close].trim();
            let off = u + 4 + rest.find(inner).unwrap_or(0);
            let (s, e) = if inner.len() >= 2 && (inner.starts_with('"') || inner.starts_with('\'')) {
                (off + 1, off + inner.len() - 1)
            } else {
                (off, off + inner.len())
            };
            Some((s, e, u + 4 + close + 1))
        }
        _ => None,
    }
}

fn skip_target(t: &str) -> bool {
    t.is_empty() || t.starts_with('#') || t.starts_with("data:") || t.contains("#{") || t.contains("@{")
}

pub fn document_links(doc: &Doc, uri: &str) -> Vec<Value> {
    link_spans(doc)
        .into_iter()
        .filter_map(|(sp, _)| {
            let t = doc.str(sp);
            (!skip_target(t)).then(|| json!({"range": doc.span_range(sp), "target": resolve_uri(uri, t)}))
        })
        .collect()
}

/// Definition of an import path under the cursor: the file it points to.
pub fn import_definition(doc: &Doc, uri: &str, off: usize) -> Vec<Value> {
    for (sp, import) in link_spans(doc) {
        if off < sp.0 || off > sp.1 {
            continue;
        }
        let t = doc.str(sp);
        if skip_target(t) || t.contains("://") {
            return Vec::new();
        }
        let Some(base) = uri_to_path(uri) else { return Vec::new() };
        let dir = base.parent().unwrap_or(Path::new("/")).to_path_buf();
        if let Some(found) = candidates(&dir, t, import).into_iter().find(|p| p.is_file()) {
            let target = path_to_uri(&found);
            let zero = json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}});
            return vec![json!({"uri": target, "range": zero})];
        }
    }
    Vec::new()
}

fn candidates(dir: &Path, rel: &str, import: bool) -> Vec<PathBuf> {
    let p = dir.join(rel);
    let mut out = vec![p.clone()];
    if import && p.extension().is_none() {
        let (parent, name) = (p.parent().unwrap_or(dir).to_path_buf(), p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
        for ext in ["scss", "less", "css", "sass"] {
            out.push(parent.join(format!("{name}.{ext}")));
            out.push(parent.join(format!("_{name}.{ext}")));
        }
    }
    out
}

pub fn resolve_uri(base: &str, rel: &str) -> String {
    if rel.contains("://") || rel.starts_with("data:") {
        return rel.to_string();
    }
    let (scheme, path) = base.split_once("://").unwrap_or(("file", base));
    let mut parts: Vec<&str> = path.split('/').collect();
    if !rel.starts_with('/') {
        parts.pop();
    } else {
        parts.truncate(1);
    }
    for seg in rel.split('/') {
        match seg {
            "." | "" => {}
            ".." => {
                if parts.len() > 1 {
                    parts.pop();
                }
            }
            s => parts.push(s),
        }
    }
    format!("{scheme}://{}", parts.join("/"))
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let p = uri.strip_prefix("file://")?;
    let b = p.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if let Some(v) = p.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    Some(PathBuf::from(String::from_utf8_lossy(&out).to_string()))
}

fn path_to_uri(p: &Path) -> String {
    let s = p.to_string_lossy().replace(' ', "%20");
    format!("file://{s}")
}
