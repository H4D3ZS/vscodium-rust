//! Feature fixtures: each LSP feature exercised against real files.

use ls_css::api::request;
use ls_css::diag::diagnostics;
use ls_css::doc::Doc;
use ls_css::scan::Lang;
use serde_json::{json, Value};

fn load(name: &str, lang: Lang) -> (Doc, String) {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap();
    (Doc::new(text, lang), format!("file://{path}"))
}

fn pos(doc: &Doc, needle: &str, delta: usize) -> Value {
    let off = doc.text.find(needle).unwrap_or_else(|| panic!("{needle} missing")) + delta;
    let (line, character) = doc.li.position(&doc.text, off);
    json!({"line": line, "character": character})
}

fn call(doc: &Doc, uri: &str, method: &str, params: Value) -> Value {
    request(doc, uri, method, &params).expect("known method").expect("ok")
}

fn at(doc: &Doc, uri: &str, method: &str, needle: &str, delta: usize) -> Value {
    let p = json!({"textDocument": {"uri": uri}, "position": pos(doc, needle, delta)});
    call(doc, uri, method, p)
}

fn codes(doc: &Doc) -> Vec<String> {
    diagnostics(doc).iter().map(|d| d["code"].as_str().unwrap().to_string()).collect()
}

#[test]
fn css_lint_diagnostics() {
    let (doc, _) = load("sample.css", Lang::Css);
    let c = codes(&doc);
    for want in ["unknownProperties", "duplicateProperties", "vendorPrefix", "emptyRules"] {
        assert!(c.contains(&want.to_string()), "missing {want} in {c:?}");
    }
    assert!(!c.contains(&"syntax".to_string()), "{c:?}");
    let d = diagnostics(&doc);
    let unknown = d.iter().find(|d| d["code"] == "unknownProperties").unwrap();
    assert!(unknown["message"].as_str().unwrap().contains("colr"));
    assert_eq!(unknown["range"]["start"]["line"], 4);
}

#[test]
fn syntax_error_is_reported() {
    let doc = Doc::new("a { color: red;; } }\nb { @@ }".into(), Lang::Css);
    assert!(codes(&doc).contains(&"syntax".to_string()));
}

#[test]
fn scss_and_less_parse_clean() {
    let (scss, _) = load("sample.scss", Lang::Scss);
    assert!(codes(&scss).is_empty(), "{:?}", diagnostics(&scss));
    let (less, _) = load("sample.less", Lang::Less);
    assert!(codes(&less).is_empty(), "{:?}", diagnostics(&less));
}

#[test]
fn completion_properties_values_units() {
    let doc = Doc::new("a {\n  dis\n}\nb { display: fl }\nc { width: 10 }\nd { color: re }".into(), Lang::Css);
    let uri = "file:///t.css";
    let items = |needle: &str, d: usize| at(&doc, uri, "textDocument/completion", needle, d)["items"].clone();
    let props = items("dis", 3);
    assert!(props.as_array().unwrap().iter().any(|i| i["label"] == "display"));
    let vals = items("fl", 2);
    assert!(vals.as_array().unwrap().iter().any(|i| i["label"] == "flex"));
    let units = items("10", 2);
    assert!(units.as_array().unwrap().iter().any(|i| i["label"] == "px"));
    let colors = items("re }", 2);
    assert!(colors.as_array().unwrap().iter().any(|i| i["label"] == "red"));
}

#[test]
fn completion_selectors_and_at_rules() {
    let uri = "file:///t.css";
    let labels = |src: &str, needle: &str, d: usize| -> Vec<String> {
        let doc = Doc::new(src.into(), Lang::Css);
        at(&doc, uri, "textDocument/completion", needle, d)["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["label"].as_str().unwrap().to_string())
            .collect()
    };
    let base = ".card { }\n#hero { }\n";
    assert!(labels(&format!("{base}.car"), ".car", 4).contains(&"card".to_string()));
    assert!(labels(&format!("{base}#he"), "#he", 3).contains(&"hero".to_string()));
    assert!(labels(&format!("{base}a:ho"), ":ho", 3).contains(&"hover".to_string()));
    assert!(labels(&format!("{base}a::bef"), "::bef", 5).contains(&"before".to_string()));
    assert!(labels(&format!("{base}@me"), "@me", 3).contains(&"@media".to_string()));
}

#[test]
fn completion_scss_variables() {
    let (doc, uri) = load("sample.scss", Lang::Scss);
    let items = at(&doc, &uri, "textDocument/completion", "$primary;\n  margin", 0)["items"].clone();
    let items = items.as_array().unwrap();
    assert!(items.iter().any(|i| i["label"] == "$gap") || items.iter().any(|i| i["label"] == "$primary"));
}

#[test]
fn hover_property_with_support() {
    let (doc, uri) = load("sample.css", Lang::Css);
    let h = at(&doc, &uri, "textDocument/hover", "display: flex", 2);
    let md = h["contents"]["value"].as_str().unwrap();
    assert!(md.contains("**display**") && md.contains("Browser support") && md.contains("Chrome"));
    assert!(md.contains("developer.mozilla.org"));
    assert!(at(&doc, &uri, "textDocument/hover", ".empty", 1).is_null());
}

#[test]
fn colors_and_presentations() {
    let (doc, uri) = load("sample.css", Lang::Css);
    let cols = call(&doc, &uri, "textDocument/documentColor", json!({"textDocument": {"uri": uri}}));
    let cols = cols.as_array().unwrap();
    assert!(cols.len() >= 3, "{cols:?}"); // #336699, rgba(), hsl()
    let first = &cols[0];
    assert!((first["color"]["red"].as_f64().unwrap() - 0.2).abs() < 1e-9);
    let pres = call(
        &doc,
        &uri,
        "textDocument/colorPresentation",
        json!({"color": first["color"], "range": first["range"]}),
    );
    let labels: Vec<&str> = pres.as_array().unwrap().iter().map(|p| p["label"].as_str().unwrap()).collect();
    assert_eq!(labels[0], "rgb(51, 102, 153)");
    assert_eq!(labels[1], "#336699");
    assert!(labels[2].starts_with("hsl("));
}

#[test]
fn symbols_fold_selection() {
    let (doc, uri) = load("sample.css", Lang::Css);
    let syms = call(&doc, &uri, "textDocument/documentSymbol", json!({}));
    let names: Vec<&str> = syms.as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert!(names.contains(&".empty") && names.contains(&"@media (min-width: 600px)"), "{names:?}");
    let folds = call(&doc, &uri, "textDocument/foldingRange", json!({}));
    let folds = folds.as_array().unwrap();
    assert!(folds.iter().any(|f| f["kind"] == "comment"));
    assert!(folds.iter().any(|f| f["startLine"] == 3 && f["endLine"] == 10));
    let p = pos(&doc, "colr", 1);
    let sel = call(&doc, &uri, "textDocument/selectionRange", json!({"positions": [p]}));
    let mut depth = 0;
    let mut cur = &sel[0];
    while !cur.is_null() {
        depth += 1;
        cur = &cur["parent"];
    }
    assert!(depth >= 3, "{sel}");
}

#[test]
fn scss_rename_definition_references() {
    let (doc, uri) = load("sample.scss", Lang::Scss);
    let p = json!({"textDocument": {"uri": uri}, "position": pos(&doc, "$primary;", 2), "newName": "brand"});
    let edit = call(&doc, &uri, "textDocument/rename", p.clone());
    let edits = edit["changes"][&uri].as_array().unwrap();
    assert_eq!(edits.len(), 3); // declaration + color + darken()
    assert!(edits.iter().all(|e| e["newText"] == "$brand"));
    let def = call(&doc, &uri, "textDocument/definition", p.clone());
    assert_eq!(def[0]["range"]["start"]["line"], 2);
    let refs = call(&doc, &uri, "textDocument/references", p);
    assert_eq!(refs.as_array().unwrap().len(), 3);
}

#[test]
fn custom_property_rename() {
    let (doc, uri) = load("sample.css", Lang::Css);
    let p = json!({"textDocument": {"uri": uri}, "position": pos(&doc, "--gap)", 3), "newName": "space"});
    let edit = call(&doc, &uri, "textDocument/rename", p);
    assert_eq!(edit["changes"][&uri].as_array().unwrap().len(), 2);
}

#[test]
fn import_definition_and_links() {
    let (doc, uri) = load("sample.scss", Lang::Scss);
    let def = at(&doc, &uri, "textDocument/definition", "\"partial\"", 3);
    assert!(def[0]["uri"].as_str().unwrap().ends_with("/_partial.scss"), "{def}");
    let links = call(&doc, &uri, "textDocument/documentLink", json!({}));
    assert_eq!(links.as_array().unwrap().len(), 2);
}

#[test]
fn formatting_normalizes() {
    let doc = Doc::new("a>b,c{color:red;margin :0}\n\n\n\n/* c */\n.x{ }".into(), Lang::Css);
    let r = call(&doc, "file:///t.css", "textDocument/formatting", json!({"options": {"tabSize": 2, "insertSpaces": true}}));
    let out = r[0]["newText"].as_str().unwrap();
    assert_eq!(out, "a > b,\nc {\n  color: red;\n  margin: 0\n}\n\n/* c */\n.x {\n}\n");
    let again = Doc::new(out.to_string(), Lang::Css);
    let r2 = call(&again, "file:///t.css", "textDocument/formatting", json!({"options": {"tabSize": 2, "insertSpaces": true}}));
    assert_eq!(r2, json!([]), "formatting must be idempotent");
}

#[test]
fn emmet_css_completion() {
    let doc = Doc::new("a {\n  m10\n}".into(), Lang::Css);
    let items = at(&doc, "file:///t.css", "textDocument/completion", "m10", 3)["items"].clone();
    let hit = items.as_array().unwrap().iter().find(|i| i["detail"] == "Emmet abbreviation").expect("emmet item");
    assert!(hit["textEdit"]["newText"].as_str().unwrap().starts_with("margin: 10px"));
}
