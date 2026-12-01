//! Real stdio session against the built `vscodium-json-ls` binary:
//! initialize -> didOpen -> publishDiagnostics -> completion -> hover (+ outline, format).
//! The schema comes from the schemastore catalog (`tsconfig*.json`) served from a
//! pre-filled offline cache, so the test needs no network.

#[path = "../../schema-engine/tests/support/stdio_client.rs"]
mod stdio_client;

use serde_json::{json, Value};
use std::path::PathBuf;
use stdio_client::Client;

const TSCONFIG_URL: &str = "https://www.schemastore.org/tsconfig.json";

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../schema-engine/tests/fixtures/schemas").join(name)
}

fn start(cache: &std::path::Path) -> Client {
    std::fs::copy(fixture("tsconfig.json"), cache.join(schema_engine::fetch::cache_file_name(TSCONFIG_URL))).unwrap();
    let mut c = Client::spawn(env!("CARGO_BIN_EXE_vscodium-json-ls"), cache);
    let init = c.request("initialize", json!({"processId": null, "rootUri": "file:///work", "capabilities": {}}));
    assert!(init["capabilities"]["completionProvider"].is_object());
    assert_eq!(init["serverInfo"]["name"], "vscodium-json-ls");
    c.notify("initialized", json!({}));
    c
}

const DOC: &str = "{\n  // build settings\n  \"compilerOptions\": {\n    \"strict\": \"yes\",\n    \"target\": \"\"\n  }\n}\n";
const URI: &str = "file:///work/app/tsconfig.json";

fn pos_of(needle: &str, extra: usize) -> Value {
    let off = DOC.find(needle).unwrap() + extra;
    let line = DOC[..off].matches('\n').count();
    let col = off - DOC[..off].rfind('\n').map_or(0, |i| i + 1);
    json!({"line": line, "character": col})
}

#[test]
fn full_session() {
    let cache = tempfile::tempdir().unwrap();
    let mut c = start(cache.path());
    c.notify("textDocument/didOpen", json!({"textDocument": {"uri": URI, "languageId": "jsonc", "version": 1, "text": DOC}}));

    // Schema loads on a worker thread, so wait for the publish that carries schema problems.
    let diags = c.wait_for("textDocument/publishDiagnostics", |p| {
        p["diagnostics"].as_array().is_some_and(|d| d.iter().any(|x| x["message"].as_str().unwrap_or("").contains("Incorrect type")))
    });
    let d = diags["diagnostics"].as_array().unwrap().iter().find(|x| x["code"] == "type").unwrap();
    assert_eq!(d["source"], "vscodium-json-ls");
    assert_eq!(d["range"]["start"], pos_of("\"yes\"", 0));
    assert_eq!(d["range"]["end"], pos_of("\"yes\"", 5));
    assert_eq!(d["severity"], 1);

    // Completion: enum values of "target".
    let r = c.request("textDocument/completion", json!({"textDocument": {"uri": URI}, "position": pos_of("\"target\": \"", 11)}));
    let labels: Vec<String> = r.as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap().to_ascii_lowercase()).collect();
    assert!(labels.contains(&"es2022".to_string()), "{labels:?}");

    // Completion: property names inside compilerOptions.
    let r = c.request("textDocument/completion", json!({"textDocument": {"uri": URI}, "position": pos_of("\"strict\"", 0)}));
    let items = r.as_array().unwrap();
    assert!(items.iter().any(|i| i["label"] == "module" && i["kind"] == 10), "properties offered");

    // Hover on a key.
    let h = c.request("textDocument/hover", json!({"textDocument": {"uri": URI}, "position": pos_of("\"strict\"", 3)}));
    assert!(h["contents"]["value"].as_str().unwrap().to_lowercase().contains("strict"), "{h}");
    assert_eq!(h["range"]["start"], pos_of("\"strict\"", 0));

    // Outline, folding, selection, formatting.
    let sym = c.request("textDocument/documentSymbol", json!({"textDocument": {"uri": URI}}));
    assert_eq!(sym[0]["name"], "compilerOptions");
    assert_eq!(sym[0]["children"][0]["name"], "strict");
    let fold = c.request("textDocument/foldingRange", json!({"textDocument": {"uri": URI}}));
    assert!(fold.as_array().unwrap().iter().any(|f| f["startLine"] == 0 && f["endLine"] == 6));
    let sel = c.request("textDocument/selectionRange", json!({"textDocument": {"uri": URI}, "positions": [pos_of("\"yes\"", 2)]}));
    assert!(sel[0]["parent"].is_object());
    let edits = c.request("textDocument/formatting", json!({"textDocument": {"uri": URI}, "options": {"tabSize": 4, "insertSpaces": true}}));
    assert!(edits[0]["newText"].as_str().unwrap().contains("\n    \"compilerOptions\": {\n        \"strict\""), "{edits}");

    // Edit the document: the type error goes away.
    let fixed = DOC.replace("\"yes\"", "true");
    c.notify("textDocument/didChange", json!({"textDocument": {"uri": URI, "version": 2}, "contentChanges": [{"text": fixed}]}));
    c.wait_for("textDocument/publishDiagnostics", |p| p["diagnostics"].as_array().is_some_and(|d| d.iter().all(|x| x["code"] != "type")) && p["version"].is_null());
    assert!(c.shutdown().success());
}

#[test]
fn syntax_errors_and_user_schema_settings() {
    let cache = tempfile::tempdir().unwrap();
    let mut c = start(cache.path());
    c.notify(
        "workspace/didChangeConfiguration",
        json!({"settings": {"json": {"schemas": [{"fileMatch": ["*.cfg.json"], "schema": {"type": "object", "required": ["name"], "properties": {"name": {"type": "string", "description": "Entry name"}}}}]}}}),
    );
    let uri = "file:///work/a.cfg.json";
    c.notify("textDocument/didOpen", json!({"textDocument": {"uri": uri, "languageId": "json", "version": 1, "text": "{ \"other\": 1,, }"}}));
    let p = c.wait_for("textDocument/publishDiagnostics", |p| {
        let m: Vec<&str> = p["diagnostics"].as_array().unwrap().iter().filter_map(|d| d["message"].as_str()).collect();
        m.iter().any(|x| x.contains("Missing property")) && m.iter().any(|x| x.contains("Property expected"))
    });
    assert!(p["diagnostics"].as_array().unwrap().iter().any(|d| d["code"] == "syntax"));
    assert!(c.shutdown().success());
}
