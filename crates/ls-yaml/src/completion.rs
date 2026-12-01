//! Make a half-typed YAML line parseable for completion.
//!
//! Only text at or after the cursor is touched, so every offset before it stays valid.

use crate::parse::parse;
use schema_engine::ast::{Kind, Node};
use schema_engine::lsp::{Parsed, View};

fn line_bounds(text: &str, off: usize) -> (usize, usize) {
    let start = text[..off].rfind('\n').map_or(0, |i| i + 1);
    let end = text[off..].find('\n').map_or(text.len(), |i| off + i);
    (start, end)
}

/// Collapse an empty scalar at the cursor to a zero-width node at the cursor and
/// stretch the containers around it. Returns true when something moved.
fn pin_empty_value(n: &mut Node, text: &str, off: usize) -> bool {
    let empty = |n: &Node| matches!(n.kind, Kind::Null) && text.get(n.start..n.end).is_some_and(|s| s.trim().is_empty());
    let mut pinned = false;
    match &mut n.kind {
        Kind::Object(props) => {
            for p in props {
                let Some(v) = &mut p.value else { continue };
                let after_colon = text.get(p.key_end..off).is_some_and(|b| b.contains(':'));
                let next_is_colon = text[off..].lines().next().unwrap_or("").trim_start().starts_with(':');
                if empty(v) && v.start >= p.key_end && after_colon && !next_is_colon {
                    v.start = off;
                    v.end = off;
                    pinned = true;
                } else {
                    pinned |= pin_empty_value(v, text, off);
                }
            }
        }
        Kind::Array(items) => {
            let dash = text.get(..off).is_some_and(|t| t.trim_end().ends_with('-'));
            for i in items {
                if empty(i) && i.start + 1 >= off && dash {
                    i.start = off;
                    i.end = off;
                    pinned = true;
                } else {
                    pinned |= pin_empty_value(i, text, off);
                }
            }
        }
        _ => {}
    }
    if pinned {
        n.end = n.end.max(off);
    }
    pinned
}

pub fn view(text: &str, off: usize) -> View {
    let off = off.min(text.len());
    let (ls, le) = line_bounds(text, off);
    let line = &text[ls..le];
    let trimmed = line.trim();
    let mut patched = None;
    let mut key_colon = None;
    let mut placeholder = false;
    if trimmed.is_empty() {
        // Blank (indented) line: a placeholder key at the cursor column.
        patched = Some(format!("{}x:{}", &text[..off], &text[off..]));
        key_colon = Some(false);
        placeholder = true;
    } else if !trimmed.contains(':') && !trimmed.starts_with(['-', '#', '|', '>']) && off <= ls + line.trim_end().len() {
        // A bare word is a key still being typed.
        let end = ls + line.trim_end().len();
        patched = Some(format!("{}:{}", &text[..end], &text[end..]));
        key_colon = Some(false);
    }
    let src = patched.as_deref().unwrap_or(text);
    let mut parsed: Parsed = parse(src);
    if placeholder {
        unplace(&mut parsed.roots, off);
    }
    parsed.roots.iter_mut().for_each(|r| {
        pin_empty_value(r, src, off);
    });
    if parsed.roots.is_empty() {
        parsed.roots.push(Node::new(Kind::Object(Vec::new()), off, off));
    }
    View { text: src.to_string(), parsed, key_colon }
}

/// Turn the `x` placeholder key into an empty, zero-width key at the cursor.
fn unplace(roots: &mut [Node], off: usize) {
    fn walk(n: &mut Node, off: usize) {
        match &mut n.kind {
            Kind::Object(props) => {
                for p in props {
                    if p.key == "x" && p.key_start == off {
                        p.key.clear();
                        p.key_end = p.key_start;
                        if let Some(v) = &mut p.value {
                            v.start = off;
                            v.end = off;
                        }
                    } else if let Some(v) = &mut p.value {
                        walk(v, off);
                    }
                }
            }
            Kind::Array(items) => items.iter_mut().for_each(|i| walk(i, off)),
            _ => {}
        }
    }
    roots.iter_mut().for_each(|r| walk(r, off));
}
