//! Selector and at-rule completion (classes/ids from the same file, pseudos, tags).

use crate::complete::{item, Ctx, K_CLASS, K_KEYWORD};
use crate::data::db;
use crate::scan::{Kind, Lang};
use crate::text::is_ident_byte;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const SCSS_AT: &[&str] = &[
    "@mixin", "@include", "@function", "@return", "@if", "@else", "@each", "@for", "@while",
    "@use", "@forward", "@extend", "@debug", "@warn", "@error", "@at-root", "@content",
];
const HTML_TAGS: &str = "a abbr address article aside audio b blockquote body br button canvas caption cite code \
col colgroup dd details div dl dt em fieldset figcaption figure footer form h1 h2 h3 h4 h5 h6 head header hr html \
i iframe img input label legend li link main mark menu nav ol optgroup option p picture pre progress section select \
small source span strong sub summary sup svg table tbody td template textarea tfoot th thead time tr u ul video";

fn word_range(c: &Ctx) -> (usize, usize) {
    let b = c.doc.text.as_bytes();
    let mut s = c.off;
    while s > 0 && (is_ident_byte(b[s - 1]) || b[s - 1] == b'@') {
        s -= 1;
    }
    let mut e = c.off;
    while e < b.len() && is_ident_byte(b[e]) {
        e += 1;
    }
    (s, e)
}

pub fn at_rule_items(c: &Ctx) -> Vec<Value> {
    let (s, e) = word_range(c);
    let range = c.doc.range(s, e);
    let mut out: Vec<Value> = db()
        .atrules
        .iter()
        .map(|(n, syn)| item(n, K_KEYWORD, syn, range.clone(), n, false))
        .collect();
    if c.doc.lang == Lang::Scss {
        out.extend(SCSS_AT.iter().map(|n| item(n, K_KEYWORD, "SCSS", range.clone(), n, false)));
    }
    out
}

pub fn selector_items(c: &Ctx) -> Vec<Value> {
    let (s, e) = word_range(c);
    let b = c.doc.text.as_bytes();
    let prefix = if s > 0 { b[s - 1] } else { b' ' };
    let range = c.doc.range(s, e);
    match prefix {
        b'.' => names(c, '.').iter().map(|n| item(n, K_CLASS, "class", range.clone(), n, false)).collect(),
        b'#' => names(c, '#').iter().map(|n| item(n, K_CLASS, "id", range.clone(), n, false)).collect(),
        b':' => pseudo_items(c, s),
        _ => HTML_TAGS.split(' ').map(|t| item(t, K_CLASS, "element", range.clone(), t, false)).collect(),
    }
}

fn pseudo_items(c: &Ctx, s: usize) -> Vec<Value> {
    let b = c.doc.text.as_bytes();
    let double = s >= 2 && b[s - 2] == b':';
    let e = word_range(c).1;
    let range = c.doc.range(s, e);
    db().pseudos
        .iter()
        .filter(|(n, _)| n.starts_with("::") == double)
        .map(|(n, syn)| {
            let bare = n.trim_start_matches(':');
            let func = bare.ends_with("()");
            let name = bare.trim_end_matches("()");
            let text = if func { format!("{name}($0)") } else { name.to_string() };
            let mut it = item(name, K_KEYWORD, syn, range.clone(), &text, func);
            it["insertTextFormat"] = json!(if func { 2 } else { 1 });
            it
        })
        .collect()
}

/// Class (`.`) or id (`#`) names used in selectors of this document.
fn names(c: &Ctx, marker: char) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    c.doc.sheet.walk(&mut |n, _| {
        if n.kind != Kind::Rule || set.len() >= 2000 {
            return;
        }
        let h = c.doc.str(n.head);
        let mut depth = 0i32;
        let bytes = h.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                ch if depth == 0 && ch as char == marker => {
                    let st = i + 1;
                    let mut j = st;
                    while j < bytes.len() && is_ident_byte(bytes[j]) {
                        j += 1;
                    }
                    if j > st && !bytes[st].is_ascii_digit() {
                        set.insert(h[st..j].to_string());
                    }
                    i = j.saturating_sub(1);
                }
                _ => {}
            }
            i += 1;
        }
    });
    set
}
