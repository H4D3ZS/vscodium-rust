//! Real stdio session against the built `vscodium-yaml-ls` binary.
//! Workflow files get their schema from the schemastore catalog (served from a
//! pre-filled offline cache); the second document uses the modeline.

#[path = "../../schema-engine/tests/support/stdio_client.rs"]
mod stdio_client;

use serde_json::{json, Value};
use std::path::PathBuf;
use stdio_client::Client;

const WORKFLOW_URL: &str = "https://www.schemastore.org/github-workflow.json";

fn schemas_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../schema-engine/tests/fixtures/schemas").canonicalize().unwrap()
}

fn pos(text: &str, needle: &str, extra: usize) -> Value {
    let off = text.find(needle).unwrap() + extra;
    let line = text[..off].matches('\n').count();
    json!({"line": line, "character": off - text[..off].rfind('\n').map_or(0, |i| i + 1)})
}

#[test]
fn full_session() {
    let cache = tempfile::tempdir().unwrap();
    std::fs::copy(schemas_dir().join("gh-workflow.json"), cache.path().join(schema_engine::fetch::cache_file_name(WORKFLOW_URL))).unwrap();
    let mut c = Client::spawn(env!("CARGO_BIN_EXE_vscodium-yaml-ls"), cache.path());
    let init = c.request("initialize", json!({"processId": null, "rootUri": "file:///work", "capabilities": {}}));
    assert_eq!(init["serverInfo"]["name"], "vscodium-yaml-ls");
    c.notify("initialized", json!({}));

    let doc = std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ci.yml")).unwrap();
    let uri = "file:///work/.github/workflows/ci.yml";
    c.notify("textDocument/didOpen", json!({"textDocument": {"uri": uri, "languageId": "yaml", "version": 1, "text": doc}}));
    let at_soon = pos(&doc, "soon", 0);
    let p = c.wait_for("textDocument/publishDiagnostics", |p| p["diagnostics"].as_array().is_some_and(|d| d.iter().any(|x| x["range"]["start"] == at_soon)));
    let d = p["diagnostics"].as_array().unwrap().iter().find(|x| x["range"]["start"] == at_soon).unwrap();
    assert_eq!(d["range"]["start"], pos(&doc, "soon", 0));
    assert_eq!(d["range"]["end"], pos(&doc, "soon", 4));
    assert_eq!(d["source"], "vscodium-yaml-ls");

    let h = c.request("textDocument/hover", json!({"textDocument": {"uri": uri}, "position": pos(&doc, "runs-on", 2)}));
    assert!(h["contents"]["value"].as_str().unwrap().contains("runner"), "{h}");

    let sym = c.request("textDocument/documentSymbol", json!({"textDocument": {"uri": uri}}));
    assert_eq!(sym[0]["name"], "name");
    assert!(sym.as_array().unwrap().iter().any(|s| s["name"] == "jobs" && s["children"][0]["name"] == "build"));
    let fold = c.request("textDocument/foldingRange", json!({"textDocument": {"uri": uri}}));
    assert!(fold.as_array().unwrap().iter().any(|f| f["startLine"] == 5), "{fold}");

    // Completion on a half-typed key: the line only parses once the server patches it.
    let typing = doc.replace("    timeout-minutes: soon\n", "    ti\n");
    c.notify("textDocument/didChange", json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": typing}]}));
    let r = c.request("textDocument/completion", json!({"textDocument": {"uri": uri}, "position": pos(&typing, "    ti\n", 6)}));
    let item = r.as_array().unwrap().iter().find(|i| i["label"] == "timeout-minutes").unwrap_or_else(|| panic!("{r}"));
    assert_eq!(item["textEdit"]["newText"], "timeout-minutes: ${1:360}");
    assert_eq!(item["insertTextFormat"], 2);

    // Modeline schema on a second document (absolute file URL).
    let compose = schemas_dir().join("compose-spec.json");
    let text = format!("# yaml-language-server: $schema=file://{}\nservices:\n  web:\n    image: 5\n", compose.display());
    let uri2 = "file:///work/stack.yaml";
    c.notify("textDocument/didOpen", json!({"textDocument": {"uri": uri2, "languageId": "yaml", "version": 1, "text": text}}));
    let p = c.wait_for("textDocument/publishDiagnostics", |p| p["uri"] == uri2 && p["diagnostics"].as_array().is_some_and(|d| !d.is_empty()));
    assert_eq!(p["diagnostics"][0]["range"]["start"], pos(&text, "5\n", 0));

    // Formatting.
    let messy = "a: 1   \n\n\n\nb: 2";
    c.notify("textDocument/didOpen", json!({"textDocument": {"uri": "file:///work/m.yaml", "languageId": "yaml", "version": 1, "text": messy}}));
    let edits = c.request("textDocument/formatting", json!({"textDocument": {"uri": "file:///work/m.yaml"}, "options": {"tabSize": 2, "insertSpaces": true}}));
    assert_eq!(edits[0]["newText"], "a: 1\n\nb: 2\n");
    assert!(c.shutdown().success());
}

#[test]
fn syntax_error_is_reported_with_position() {
    let cache = tempfile::tempdir().unwrap();
    let mut c = Client::spawn(env!("CARGO_BIN_EXE_vscodium-yaml-ls"), cache.path());
    c.request("initialize", json!({"processId": null, "capabilities": {}}));
    c.notify("initialized", json!({}));
    c.notify("textDocument/didOpen", json!({"textDocument": {"uri": "file:///w/x.yaml", "languageId": "yaml", "version": 1, "text": "a: 1\nb: [1, 2\nc: 3\n"}}));
    let p = c.wait_for("textDocument/publishDiagnostics", |p| p["diagnostics"].as_array().is_some_and(|d| d.iter().any(|x| x["code"] == "syntax")));
    let d = &p["diagnostics"][0];
    assert_eq!(d["severity"], 1);
    assert!(d["range"]["start"]["line"].as_u64().unwrap() >= 1);
    assert!(c.shutdown().success());
}
