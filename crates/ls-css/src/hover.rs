//! Hover: property docs with syntax and browser support, at-rules, pseudos, functions.

use crate::data::{db, support_line, Prop};
use crate::doc::Doc;
use crate::scan::{Kind, Node, Span};
use crate::text::is_ident_byte;
use serde_json::{json, Value};

const MDN: &str = "https://developer.mozilla.org/docs/Web/CSS";

pub fn hover(doc: &Doc, off: usize) -> Value {
    let Some(node) = find_node(&doc.sheet.nodes, off) else { return Value::Null };
    let b = doc.text.as_bytes();
    let (mut s, mut e) = (off.min(b.len()), off.min(b.len()));
    while s > 0 && (is_ident_byte(b[s - 1]) || b[s - 1] == b'@') {
        s -= 1;
    }
    while e < b.len() && is_ident_byte(b[e]) {
        e += 1;
    }
    if s == e {
        return Value::Null;
    }
    let word = &doc.text[s..e];
    let md = if matches!(node.kind, Kind::Decl) && in_span(node.head, off) {
        db().prop(word).map(|p| property_md(word, p))
    } else if word.starts_with('@') {
        at_rule_md(word)
    } else if in_span(node.value, off) && b.get(e) == Some(&b'(') {
        function_md(word)
    } else if node.kind == Kind::Rule && in_span(node.head, off) {
        pseudo_md(doc, word, s)
    } else {
        None
    };
    match md {
        Some(m) => json!({"contents": {"kind": "markdown", "value": m}, "range": doc.range(s, e)}),
        None => Value::Null,
    }
}

fn in_span(sp: Span, off: usize) -> bool {
    off >= sp.0 && off <= sp.1
}

/// Innermost node whose head/value (not body) holds `off`.
fn find_node(nodes: &[Node], off: usize) -> Option<&Node> {
    for n in nodes {
        if off < n.start || off > n.end {
            continue;
        }
        if let Some(c) = find_node(&n.children, off) {
            return Some(c);
        }
        return Some(n);
    }
    None
}

fn property_md(name: &str, p: &Prop) -> String {
    let mut out = format!("**{}**", p.name);
    if p.flags.contains('d') {
        out.push_str(" (deprecated)");
    } else if p.flags.contains('x') {
        out.push_str(" (experimental)");
    } else if !p.flags.contains('s') {
        out.push_str(" (non-standard)");
    }
    out.push_str("\n\n");
    if let Some(d) = db().doc(p.name) {
        out.push_str(d);
        out.push_str("\n\n");
    }
    if !p.syntax.is_empty() {
        out.push_str(&format!("Syntax: `{}`\n\n", p.syntax));
    }
    if !p.initial.is_empty() {
        out.push_str(&format!("Initial: `{}` | Inherited: {}\n\n", p.initial, if p.inherited { "yes" } else { "no" }));
    }
    out.push_str(&format!("Browser support: {}\n\n[MDN Reference]({MDN}/{name})", support_line(p)));
    out
}

fn at_rule_md(word: &str) -> Option<String> {
    let (n, syn) = db().atrules.iter().find(|(n, _)| *n == word)?;
    let slug = n.trim_start_matches('@');
    Some(format!("**{n}**\n\nSyntax: `{syn}`\n\n[MDN Reference]({MDN}/@{slug})"))
}

fn function_md(word: &str) -> Option<String> {
    let (n, syn) = db().functions.iter().find(|(n, _)| *n == word)?;
    Some(format!("**{n}()**\n\nSyntax: `{syn}`\n\n[MDN Reference]({MDN}/{n})"))
}

fn pseudo_md(doc: &Doc, word: &str, start: usize) -> Option<String> {
    let colons = doc.text[..start].bytes().rev().take_while(|&c| c == b':').count().min(2);
    if colons == 0 {
        return None;
    }
    let full = format!("{}{}", ":".repeat(colons), word);
    let (n, syn) = db().pseudos.iter().find(|(n, _)| n.trim_end_matches("()") == full)?;
    let kind = if colons == 2 { "Pseudo-element" } else { "Pseudo-class" };
    Some(format!("**{n}** ({kind})\n\nSyntax: `{syn}`\n\n[MDN Reference]({MDN}/{full})"))
}
