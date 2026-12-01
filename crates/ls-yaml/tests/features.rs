//! YAML parsing with spans, and schema features on GitHub Actions and Compose files.

use ls_yaml::{parse_yaml, YamlLanguage};
use schema_engine::ast::Kind;
use schema_engine::complete::{complete, Request, Syntax};
use schema_engine::hover::hover;
use schema_engine::loader::{load_wanted, BundledLoader};
use schema_engine::lsp::Language;
use schema_engine::validate::{validate, Options};
use schema_engine::Registry;
use std::fs;
use std::path::Path;

fn schema(file: &str) -> (Registry, String) {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../schema-engine/tests/fixtures/schemas").join(file);
    let mut reg = Registry::new();
    let uri = format!("memory://yaml/{file}");
    reg.add(&uri, serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap()).unwrap();
    load_wanted(&mut reg, &BundledLoader);
    (reg, uri)
}

fn fixture(name: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).unwrap()
}

#[test]
fn anchors_aliases_and_merge_keys() {
    let text = fixture("docker-compose.yml");
    let p = parse_yaml(&text);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let v = p.roots[0].to_value();
    assert_eq!(v["services"]["web"]["restart"], "unless-stopped");
    assert_eq!(v["services"]["db"]["environment"]["LOG"], "debug");
    assert_eq!(v["services"]["web"]["image"], "nginx:1.27");
    assert_eq!(v["volumes"]["data"], serde_json::json!({}));
    assert!(v["services"]["web"].get("<<").is_none());
}

#[test]
fn multi_document_and_spans() {
    let text = "a: 1\n---\nb: [x, 2]\n---\n- é\n";
    let p = parse_yaml(text);
    assert_eq!(p.roots.len(), 3, "{:?}", p.errors);
    let b = p.roots[1].get("b").unwrap();
    assert_eq!(&text[b.start..b.end], "[x, 2]");
    let Kind::Array(items) = &p.roots[2].kind else { panic!() };
    assert_eq!(&text[items[0].start..items[0].end], "é");
}

#[test]
fn syntax_error_has_a_position_and_keeps_partial_tree() {
    let text = "a: 1\nb: [1, 2\nc: 3\n";
    let p = parse_yaml(text);
    assert!(!p.errors.is_empty());
    assert!(p.errors[0].start > 5);
    assert!(!p.roots.is_empty());
}

#[test]
fn billion_laughs_is_bounded() {
    let mut s = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
    for i in 1..9 {
        let refs = vec![format!("*a{}", i - 1); 10].join(", ");
        s.push_str(&format!("a{i}: &a{i} [{refs}]\n"));
    }
    let p = parse_yaml(&s);
    assert!(p.errors.iter().any(|e| e.message.contains("aliased")), "{:?}", p.errors.first());
}

#[test]
fn github_workflow_diagnostics_point_at_the_value() {
    let (reg, uri) = schema("gh-workflow.json");
    let text = fixture("ci.yml");
    let p = parse_yaml(&text);
    let r = validate(&reg, &uri, &p.roots[0], &Options::default()).unwrap();
    let bad = r.problems.iter().find(|x| &text[x.start..x.end] == "soon").unwrap_or_else(|| panic!("{:?}", r.problems));
    assert!(text[..bad.start].ends_with("timeout-minutes: "));
}

#[test]
fn github_workflow_completion_and_hover() {
    let (reg, uri) = schema("gh-workflow.json");
    let base = "name: CI\non: push\njobs:\n  b:\n    runs-on: ubuntu-latest\n    ";
    let text = format!("{base}ti\n");
    let off = base.len() + 2;
    let view = YamlLanguage.completion_view(&text, off, "ci.yml");
    let root = &view.parsed.roots[0];
    let req = Request { reg: &reg, schema_uri: &uri, root, text: &view.text, offset: off, syntax: Syntax::Yaml, key_colon: view.key_colon };
    let c = complete(&req);
    let t = c.iter().find(|c| c.label == "timeout-minutes").unwrap_or_else(|| panic!("{:?}", c.iter().map(|c| &c.label).collect::<Vec<_>>()));
    assert_eq!(t.insert, "timeout-minutes: ${1:360}");
    assert_eq!(&text[t.range.0..t.range.1], "ti");

    let full = fixture("ci.yml");
    let off = full.find("runs-on").unwrap() + 2;
    let p = parse_yaml(&full);
    let h = hover(&Request { reg: &reg, schema_uri: &uri, root: &p.roots[0], text: &full, offset: off, syntax: Syntax::Yaml, key_colon: None }).unwrap();
    assert!(h.markdown.contains("runner"), "{}", h.markdown);
}

#[test]
fn blank_line_offers_sibling_keys_and_enum_values() {
    let (reg, uri) = schema("compose-spec.json");
    let text = "services:\n  web:\n    image: nginx\n    \n";
    let off = text.find("    \n").unwrap() + 4;
    let view = YamlLanguage.completion_view(text, off, "compose.yml");
    let req = Request { reg: &reg, schema_uri: &uri, root: &view.parsed.roots[0], text: &view.text, offset: off, syntax: Syntax::Yaml, key_colon: view.key_colon };
    let c = complete(&req);
    let labels: Vec<&str> = c.iter().map(|c| c.label.as_str()).collect();
    assert!(labels.contains(&"ports") && labels.contains(&"restart"), "{labels:?}");
    assert!(!labels.contains(&"image"));
    let ports = c.iter().find(|c| c.label == "ports").unwrap();
    assert_eq!(ports.insert, "ports:\n  - $0");
    assert_eq!(ports.range, (off, off));

    let text = "services:\n  web:\n    privileged: \n";
    let off = text.find("privileged: ").unwrap() + 12;
    let view = YamlLanguage.completion_view(text, off, "compose.yml");
    let req = Request { reg: &reg, schema_uri: &uri, root: &view.parsed.roots[0], text: &view.text, offset: off, syntax: Syntax::Yaml, key_colon: view.key_colon };
    let c = complete(&req);
    assert!(c.iter().any(|c| c.label == "true" && c.range == (off, off)), "{:?}", c.iter().map(|c| &c.label).collect::<Vec<_>>());
}

#[test]
fn compose_fixture_validates_cleanly() {
    let (reg, uri) = schema("compose-spec.json");
    let text = fixture("docker-compose.yml");
    let p = parse_yaml(&text);
    let r = validate(&reg, &uri, &p.roots[0], &Options::default()).unwrap();
    assert!(r.problems.is_empty(), "{:?}", r.problems);
}

#[test]
fn formatting_is_conservative() {
    let text = "a: 1   \n\n\n\nb: |\n  keep   \n\n\n  me\nc: 2";
    let p = parse_yaml(text);
    let out = YamlLanguage.format(text, &p, 2, true).unwrap();
    assert_eq!(out, "a: 1\n\nb: |\n  keep   \n\n\n  me\nc: 2\n");
}
