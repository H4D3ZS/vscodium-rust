//! Completion, hover and span-accurate diagnostics against real SchemaStore schemas
//! (vendored under tests/fixtures/schemas; Apache-2.0, see docs/third-party.md).

use schema_engine::complete::{complete, CandKind, Candidate, Request, Syntax};
use schema_engine::hover::hover;
use schema_engine::json_parser::{parse, Options};
use schema_engine::loader::{load_wanted, BundledLoader};
use schema_engine::validate::{validate, Options as VOpts};
use schema_engine::Registry;
use std::fs;
use std::path::Path;

fn registry(file: &str) -> (Registry, String) {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/schemas").join(file);
    let v = serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap();
    let uri = format!("memory://fixtures/{file}");
    let mut reg = Registry::new();
    reg.add(&uri, v).unwrap();
    load_wanted(&mut reg, &BundledLoader);
    (reg, uri)
}

/// `text` holds a `|` marking the cursor.
fn at(file: &str, text: &str) -> (Registry, String, String, usize) {
    let (reg, uri) = registry(file);
    let off = text.find('|').expect("cursor marker");
    (reg, uri, text.replacen('|', "", 1), off)
}

fn complete_json(file: &str, text: &str) -> Vec<Candidate> {
    let (reg, uri, text, offset) = at(file, text);
    let root = parse(&text, Options::JSONC).root.unwrap();
    complete(&Request { reg: &reg, schema_uri: &uri, root: &root, text: &text, offset, syntax: Syntax::Json, key_colon: None })
}

fn labels(c: &[Candidate]) -> Vec<&str> {
    c.iter().map(|c| c.label.as_str()).collect()
}

#[test]
fn package_json_property_completion() {
    let c = complete_json("package.json", "{\n  \"name\": \"x\",\n  \"|\"\n}");
    let l = labels(&c);
    for want in ["version", "scripts", "dependencies", "main"] {
        assert!(l.contains(&want), "missing {want}");
    }
    assert!(!l.contains(&"name"), "existing key must not be offered again");
    let scripts = c.iter().find(|c| c.label == "scripts").unwrap();
    assert_eq!(scripts.kind, CandKind::Property);
    assert_eq!(scripts.insert, "\"scripts\": {$1}");
    assert!(scripts.doc.is_some());
}

#[test]
fn package_json_partial_key_replaces_token() {
    let c = complete_json("package.json", "{ \"vers|\" }");
    let v = c.iter().find(|c| c.label == "version").unwrap();
    assert_eq!(v.range, (2, 8));
}

#[test]
fn tsconfig_value_completion_and_hover() {
    let c = complete_json("tsconfig.json", "{ \"compilerOptions\": { \"target\": \"|\" } }");
    assert!(labels(&c).iter().any(|l| l.eq_ignore_ascii_case("es2022")), "{:?}", labels(&c));
    let c = complete_json("tsconfig.json", "{ \"compilerOptions\": { \"strict\": | } }");
    let l = labels(&c);
    assert!(l.contains(&"true") && l.contains(&"false"), "{l:?}");

    let (reg, uri, text, offset) = at("tsconfig.json", "{ \"compilerOptions\": { \"str|ict\": true } }");
    let root = parse(&text, Options::JSONC).root.unwrap();
    let h = hover(&Request { reg: &reg, schema_uri: &uri, root: &root, text: &text, offset, syntax: Syntax::Json, key_colon: None }).unwrap();
    assert!(h.markdown.to_lowercase().contains("strict"), "{}", h.markdown);
    assert_eq!(&text[h.range.0..h.range.1], "\"strict\"");
}

#[test]
fn tsconfig_diagnostic_spans_are_exact() {
    let (reg, uri) = registry("tsconfig.json");
    let text = "{\n  \"compilerOptions\": {\n    \"strict\": \"yes\",\n    \"target\": \"nope\"\n  }\n}";
    let root = parse(text, Options::JSONC).root.unwrap();
    let r = validate(&reg, &uri, &root, &VOpts::default()).unwrap();
    let strict = r.problems.iter().find(|p| p.code == "type").expect("type problem");
    assert_eq!(&text[strict.start..strict.end], "\"yes\"");
    assert!(strict.message.contains("boolean"));
    assert!(r.problems.iter().any(|p| &text[p.start..p.end] == "\"nope\""), "{:?}", r.problems);
}

#[test]
fn package_json_missing_and_unknown_type() {
    let (reg, uri) = registry("package.json");
    let text = "{ \"name\": 5, \"dependencies\": [] }";
    let root = parse(text, Options::JSON).root.unwrap();
    let r = validate(&reg, &uri, &root, &VOpts::default()).unwrap();
    assert!(r.problems.iter().any(|p| &text[p.start..p.end] == "5"));
    assert!(r.problems.iter().any(|p| &text[p.start..p.end] == "[]"));
}

#[test]
fn compose_service_keys_and_snippet_free_value() {
    let (reg, uri) = registry("compose-spec.json");
    let text = "{ \"services\": { \"web\": { \"|\" } } }";
    let off = text.find('|').unwrap();
    let text = text.replacen('|', "", 1);
    let root = parse(&text, Options::JSONC).root.unwrap();
    let c = complete(&Request { reg: &reg, schema_uri: &uri, root: &root, text: &text, offset: off, syntax: Syntax::Json, key_colon: None });
    let l = labels(&c);
    assert!(l.contains(&"image") && l.contains(&"ports") && l.contains(&"environment"), "{l:?}");
}

#[test]
fn default_snippets_offered_at_object_level() {
    let schema = serde_json::json!({
        "type": "object",
        "properties": { "a": { "type": "string" } },
        "defaultSnippets": [{ "label": "New entry", "body": { "a": "^\"${1:x}\"", "b": 1 } }]
    });
    let mut reg = Registry::new();
    reg.add("memory://s", schema).unwrap();
    let text = "{ }";
    let root = parse(text, Options::JSON).root.unwrap();
    let c = complete(&Request { reg: &reg, schema_uri: "memory://s", root: &root, text, offset: 2, syntax: Syntax::Json, key_colon: None });
    let sn = c.iter().find(|c| c.kind == CandKind::Snippet).expect("snippet");
    assert_eq!(sn.label, "New entry");
    assert!(sn.insert.contains("\"a\": \"${1:x}\""), "{}", sn.insert);
    assert!(!sn.insert.starts_with('{'));
}
