//! Value-position completion: keywords, units, colors, functions, variables.

use crate::complete::{item, Ctx, K_COLOR, K_FUNCTION, K_KEYWORD, K_UNIT, K_VARIABLE, K_VALUE};
use crate::data::db;
use crate::named_colors::NAMED;
use crate::scan::{Kind, Lang};
use crate::text::is_ident_byte;
use serde_json::{json, Value};

const UNIVERSAL: &[&str] = &["inherit", "initial", "unset", "revert", "revert-layer"];

fn value_word_start(text: &str, off: usize, floor: usize) -> usize {
    let b = text.as_bytes();
    let mut s = off;
    while s > floor && (is_ident_byte(b[s - 1]) || matches!(b[s - 1], b'$' | b'@' | b'!' | b'#' | b'.')) {
        s -= 1;
    }
    s
}

pub fn value_items(c: &Ctx, prop: &str, value_start: usize) -> Vec<Value> {
    let text = &c.doc.text;
    let ws = value_word_start(text, c.off, value_start);
    let mut we = c.off;
    while we < text.len() && is_ident_byte(text.as_bytes()[we]) {
        we += 1;
    }
    let word = &text[ws..c.off];
    let vt = &text[value_start..c.off];
    if let Some(open) = vt.rfind("var(") {
        if !vt[open..].contains(')') && (word.is_empty() || word.starts_with('-')) {
            return variable_items(c, ws, we, true);
        }
    }
    if word.starts_with('$') || (word.starts_with('@') && c.doc.lang == Lang::Less) {
        return variable_items(c, ws, we, true);
    }
    if let Some(units) = unit_items(c, word, ws, we) {
        return units;
    }
    let range = c.doc.range(ws, we);
    let mut out = vec![item("!important", K_KEYWORD, "", range.clone(), "!important", false)];
    if word.starts_with('!') {
        return out;
    }
    let (keywords, wants_color) = match db().prop(prop) {
        Some(p) => (p.values, p.syntax.contains("<color>") || p.syntax.contains("<'background-color'>")),
        None => ("", prop.contains("color") || prop == "fill" || prop == "stroke"),
    };
    for k in keywords.split('|').filter(|k| !k.is_empty()).chain(UNIVERSAL.iter().copied()) {
        out.push(item(k, K_VALUE, "", range.clone(), k, false));
    }
    if wants_color {
        for (n, v) in NAMED {
            let mut it = item(n, K_COLOR, &format!("#{v:06x}"), range.clone(), n, false);
            it["documentation"] = json!(format!("#{v:06x}"));
            out.push(it);
        }
    }
    for (n, syn) in &db().functions {
        out.push(item(&format!("{n}()"), K_FUNCTION, syn, range.clone(), &format!("{n}($0)"), true));
    }
    if c.doc.lang != Lang::Css {
        out.extend(variable_items(c, ws, we, true));
    }
    out
}

fn unit_items(c: &Ctx, word: &str, ws: usize, we: usize) -> Option<Vec<Value>> {
    let b = word.as_bytes();
    let sign = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let digits = b[sign..].iter().take_while(|ch| ch.is_ascii_digit() || **ch == b'.').count();
    let num_end = sign + digits;
    if !b[sign..num_end].iter().any(|d| d.is_ascii_digit()) {
        return None;
    }
    if !b[num_end..].iter().all(|ch| ch.is_ascii_alphabetic() || *ch == b'%') {
        return None;
    }
    let range = c.doc.range(ws + num_end, we.max(ws + b.len()));
    let mut out: Vec<Value> = db().units.iter().map(|u| item(u, K_UNIT, "unit", range.clone(), u, false)).collect();
    out.push(item("%", K_UNIT, "unit", range, "%", false));
    Some(out)
}

/// Variables declared in this document. `with_custom` adds `--x` properties.
pub fn variable_items(c: &Ctx, ws: usize, we: usize, with_custom: bool) -> Vec<Value> {
    let range = c.doc.range(ws, we);
    let typed_dollar = c.doc.text[ws..c.off].starts_with(['$', '@']);
    let mut names: Vec<(String, bool)> = Vec::new();
    c.doc.sheet.walk(&mut |n, _| {
        if names.len() >= 2000 || !matches!(n.kind, Kind::Var | Kind::Decl) {
            return;
        }
        let h = c.doc.str(n.head);
        let custom = h.starts_with("--");
        let wanted = (n.kind == Kind::Var && (typed_dollar || with_custom)) || (custom && with_custom);
        if wanted && !names.iter().any(|(x, _)| x == h) {
            names.push((h.to_string(), custom));
        }
    });
    names
        .into_iter()
        .filter(|(_, custom)| *custom || !c.doc.text[ws..c.off].starts_with("--"))
        .map(|(n, custom)| {
            let text = if custom && c.doc.text[..ws].ends_with("var(") { n.clone() } else if custom { format!("var({n})") } else { n.clone() };
            item(&n, K_VARIABLE, if custom { "custom property" } else { "variable" }, range.clone(), &text, false)
        })
        .collect()
}
