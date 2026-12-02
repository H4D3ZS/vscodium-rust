//! Exercise discovery, file routing, and document synchronization over real stdio.

use editor::languages::language_for_path;
use editor::lsp::{LspManager, NativeLspClient};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn wait_for(description: &str, mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !predicate() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {description}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn open(manager: &mut LspManager, file: &Path, text: &str) -> Arc<NativeLspClient> {
    let language = language_for_path(file);
    let client = manager.ensure_client(&language).expect(&language);
    client.did_open(file, &language, text).unwrap();
    wait_for(&format!("{} initialization", client.command), || {
        client.is_ready()
    });
    client
}

/// Run with VSCODIUM_TEST_NATIVE_LSP=1 after `cargo xtask build-ls`.
#[test]
fn staged_native_servers_handle_real_documents() {
    if std::env::var_os("VSCODIUM_TEST_NATIVE_LSP").is_none() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let mut manager = LspManager::with_extension_cache(root.clone(), &root.join("extensions"));
    let json_file = root.join("config.jsonc");
    let json = open(&mut manager, &json_file, "{\n// valid in JSONC\n\"abc\": }");
    assert!(json.command.contains("vscodium-json-ls"));
    wait_for("JSONC diagnostics", || {
        !json.get_diagnostics(&json_file).is_empty()
    });
    json.did_change(&json_file, "{\n// valid in JSONC\n\"abc\": 1\n}")
        .unwrap();
    wait_for("cleared JSONC diagnostics", || {
        json.get_diagnostics(&json_file).is_empty()
    });
    assert!(Arc::ptr_eq(&json, &manager.ensure_client("json").unwrap()));

    let yaml_file = root.join("sample.yaml");
    let yaml = open(&mut manager, &yaml_file, "key: [");
    assert!(yaml.command.contains("vscodium-yaml-ls"));
    wait_for("YAML diagnostics", || {
        !yaml.get_diagnostics(&yaml_file).is_empty()
    });
    yaml.did_change(&yaml_file, "key: [1]").unwrap();
    wait_for("cleared YAML diagnostics", || {
        yaml.get_diagnostics(&yaml_file).is_empty()
    });

    let css = open(&mut manager, &root.join("sample.css"), ".card { col }");
    assert!(css.command.contains("vscodium-css-ls"));
    for extension in ["css", "scss", "less"] {
        let path = root.join(format!("sample.{extension}"));
        let client = open(&mut manager, &path, ".card { col }");
        assert!(Arc::ptr_eq(&css, &client));
        assert!(client
            .request_completions(&path, 0, 11)
            .iter()
            .any(|item| item.label == "color"));
    }

    let html_file = root.join("index.html");
    let html = open(&mut manager, &html_file, "<di");
    assert!(html.command.contains("vscodium-html-ls"));
    assert!(html
        .request_completions(&html_file, 0, 3)
        .iter()
        .any(|item| item.label == "div"));
}

#[test]
fn clangd_resyncs_c_documents() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let mut manager = LspManager::with_extension_cache(root.clone(), &root.join("extensions"));
    if !manager
        .detected_servers
        .iter()
        .any(|server| server.language == "cpp")
    {
        return;
    }
    let path = root.join("example.c");
    let broken = "// 😀\r\nint demo(void) { return ; }";
    let fixed = "// 😀\r\nint demo(void) { return 0; }";
    std::fs::write(&path, broken).unwrap();
    let client = open(&mut manager, &path, broken);
    assert!(Arc::ptr_eq(&client, &manager.ensure_client("cpp").unwrap()));
    wait_for("C diagnostics", || {
        !client.get_diagnostics(&path).is_empty()
    });
    let ticket = client.reserve_change(&path).unwrap();
    client.did_save(&path, fixed).unwrap();
    client.did_change_if_current(&path, broken, ticket).unwrap();
    wait_for("cleared C diagnostics", || {
        client.get_diagnostics(&path).is_empty()
    });
    client.did_close(&path).unwrap();
    client.did_open(&path, "c", broken).unwrap();
    wait_for("C diagnostics after reopening", || {
        !client.get_diagnostics(&path).is_empty()
    });
}

/// Optional live check with a Python server and a TypeScript server on PATH.
#[test]
fn installed_typescript_and_python_servers_handle_each_document_id() {
    if std::env::var_os("VSCODIUM_TEST_WEB_LSP").is_none() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    std::fs::write(
        root.join("tsconfig.json"),
        r#"{"compilerOptions":{"allowJs":true,"checkJs":true,"jsx":"preserve"},"include":["*"]}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("jsx.d.ts"),
        "declare namespace JSX { interface IntrinsicElements { div: {} } }",
    )
    .unwrap();
    let mut manager = LspManager::with_extension_cache(root.clone(), &root.join("extensions"));
    for (name, broken, fixed) in [
        (
            "value.ts",
            "const tsValue: number = 'wrong';",
            "const tsValue: number = 1;",
        ),
        (
            "element.tsx",
            "export const el = <div",
            "export const el = <div />;",
        ),
        ("value.js", "const jsValue = ;", "const jsValue = 1;"),
        (
            "element.jsx",
            "export const view = <div",
            "export const view = <div />;",
        ),
        ("value.py", "number: int = 'wrong'\n", "number: int = 1\n"),
    ] {
        let path = root.join(name);
        std::fs::write(&path, broken).unwrap();
        let client = open(&mut manager, &path, broken);
        wait_for(name, || {
            client.pull_diagnostics(&path).unwrap();
            !client.get_diagnostics(&path).is_empty()
        });
        client.did_change(&path, fixed).unwrap();
        wait_for(&format!("cleared {name} diagnostics"), || {
            client.pull_diagnostics(&path).unwrap();
            client.get_diagnostics(&path).is_empty()
        });
        client.did_close(&path).unwrap();
    }
    assert_eq!(manager.clients.len(), 2);
}
