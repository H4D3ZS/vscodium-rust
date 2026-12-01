//! Diagnostics: syntax (raffia) plus lint rules over the tolerant tree.

use crate::data::{db, is_known_property};
use crate::doc::Doc;
use crate::scan::{Kind, Lang, Node};
use raffia::{ast::Stylesheet, Parser, Syntax};
use serde_json::{json, Value};

const MAX_DIAGS: usize = 500;
/// At-rules whose bodies hold descriptors, not CSS properties.
const DESCRIPTOR_AT: &[&str] = &[
    "font-face", "page", "property", "counter-style", "font-palette-values", "viewport",
    "font-feature-values", "view-transition", "position-try", "color-profile", "swash",
    "annotation", "ornaments", "stylistic", "styleset", "character-variant", "historical-forms",
];

pub fn diagnostics(doc: &Doc) -> Vec<Value> {
    let mut out = syntax_errors(doc);
    lint_level(doc, &doc.sheet.nodes, &[], true, &mut out);
    out.truncate(MAX_DIAGS);
    out
}

fn make(doc: &Doc, s: usize, e: usize, sev: u8, code: &str, msg: String) -> Value {
    json!({"range": doc.range(s, e), "severity": sev, "code": code, "source": "css", "message": msg})
}

fn syntax_errors(doc: &Doc) -> Vec<Value> {
    let syntax = match doc.lang {
        Lang::Css => Syntax::Css,
        Lang::Scss => Syntax::Scss,
        Lang::Less => Syntax::Less,
    };
    let text = doc.text.as_str();
    let res = std::panic::catch_unwind(|| {
        let mut p = Parser::new(text, syntax);
        let r = p.parse::<Stylesheet>().err();
        let mut errs: Vec<(usize, usize, String)> =
            p.recoverable_errors().iter().map(|e| (e.span.start, e.span.end, e.kind.to_string())).collect();
        if let Some(e) = r {
            errs.push((e.span.start, e.span.end, e.kind.to_string()));
        }
        errs
    });
    let errs = res.unwrap_or_default();
    errs.into_iter()
        .take(50)
        .map(|(s, e, m)| {
            let s = s.min(text.len());
            let e = e.min(text.len()).max(s);
            make(doc, s, e, 1, "syntax", m)
        })
        .collect()
}

fn lint_level(doc: &Doc, nodes: &[Node], anc: &[String], top: bool, out: &mut Vec<Value>) {
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for n in nodes {
        if out.len() >= MAX_DIAGS {
            return;
        }
        match n.kind {
            Kind::Decl => lint_decl(doc, n, nodes, (anc, top), &mut seen, out),
            Kind::Rule => {
                if n.children.is_empty() && n.closed && only_trivia(doc, n) {
                    out.push(make(doc, n.head.0, n.head.1, 2, "emptyRules", "Do not use empty rulesets".into()));
                }
                lint_level(doc, &n.children, anc, false, out);
            }
            Kind::AtRule => {
                lint_at_rule(doc, n, out);
                let mut next = anc.to_vec();
                next.push(doc.str(n.head).trim_start_matches('@').to_ascii_lowercase());
                lint_level(doc, &n.children, &next, false, out);
            }
            Kind::Var => {}
        }
    }
}

fn only_trivia(doc: &Doc, n: &Node) -> bool {
    let Some((s, e)) = n.body else { return false };
    let mut lx = crate::lex::Lexer::new(&doc.text, doc.lang);
    lx.pos = s;
    crate::lex::skip_trivia(&mut lx) >= e
}

fn lint_at_rule(doc: &Doc, n: &Node, out: &mut Vec<Value>) {
    if doc.lang != Lang::Css {
        return;
    }
    let name = doc.str(n.head).to_ascii_lowercase();
    let known = db().atrules.iter().any(|(k, _)| *k == name) || name == "@tailwind" || name == "@apply";
    if !known && !name.starts_with("@-") {
        out.push(make(doc, n.head.0, n.head.1, 2, "unknownAtRules", format!("Unknown at-rule {}", doc.str(n.head))));
    }
}

fn lint_decl<'a>(
    doc: &'a Doc,
    n: &Node,
    siblings: &[Node],
    (anc, top): (&[String], bool),
    seen: &mut Vec<(&'a str, &'a str)>,
    out: &mut Vec<Value>,
) {
    let name = doc.str(n.head);
    if name.is_empty() || n.value.0 == n.head.1 {
        // `.mixin;` style statements carry no colon: not a declaration.
        return;
    }
    if top && doc.lang == Lang::Css {
        return; // top-level declaration is a syntax error already
    }
    let lower = name.to_ascii_lowercase();
    if name.contains("#{") || name.contains("@{") || name.starts_with('$') || name.starts_with('@') {
        return;
    }
    let in_descriptor = anc.iter().any(|a| DESCRIPTOR_AT.contains(&a.as_str()));
    if !in_descriptor && !is_known_property(&lower) && !is_vendor(&lower) {
        let msg = format!("Unknown property: '{name}'");
        out.push(make(doc, n.head.0, n.head.1, 2, "unknownProperties", msg));
    }
    if is_vendor(&lower) {
        vendor_hint(doc, n, &lower, siblings, out);
    }
    if let Some(p) = db().prop(&lower) {
        if p.flags.contains('d') && !lower.starts_with('-') {
            let mut d = make(doc, n.head.0, n.head.1, 4, "deprecated", format!("'{name}' is deprecated."));
            d["tags"] = json!([2]);
            out.push(d);
        }
    }
    let val = doc.str(n.value);
    if seen.iter().any(|(k, v)| *k == name && *v == val) {
        out.push(make(doc, n.head.0, n.head.1, 2, "duplicateProperties", "Do not use duplicate style definitions".into()));
    }
    seen.push((name, val));
}

fn is_vendor(name: &str) -> bool {
    ["-webkit-", "-moz-", "-ms-", "-o-"].iter().any(|p| name.starts_with(p))
}

fn vendor_hint(doc: &Doc, n: &Node, lower: &str, siblings: &[Node], out: &mut Vec<Value>) {
    let std_name = lower.splitn(3, '-').nth(2).unwrap_or("");
    if std_name.is_empty() || db().prop(std_name).is_none() {
        return;
    }
    let has_std = siblings.iter().any(|s| s.kind == Kind::Decl && doc.str(s.head).eq_ignore_ascii_case(std_name));
    if !has_std {
        let msg = format!("Also define the standard property '{std_name}' for compatibility");
        out.push(make(doc, n.head.0, n.head.1, 2, "vendorPrefix", msg));
    }
}
