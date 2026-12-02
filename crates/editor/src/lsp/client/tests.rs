use super::*;

#[test]
fn uri_roundtrips_spaces_and_unicode() {
    let p = Path::new("/tmp/my proj/é/lib.rs");
    let uri = path_to_uri(p);
    assert_eq!(uri, "file:///tmp/my%20proj/%C3%A9/lib.rs");
    #[cfg(unix)]
    assert_eq!(uri_to_path(&uri), p);
}

#[test]
fn windows_drive_uri_decodes_to_backslashes() {
    assert_eq!(
        uri_to_path("file:///C:/Users/a%20b/x.rs"),
        PathBuf::from("C:\\Users\\a b\\x.rs")
    );
}

#[cfg(unix)]
#[test]
fn unix_uri_keeps_its_leading_slash() {
    // Regression: the old decoder stripped the root slash, so diagnostics
    // published for `/home/x/a.rs` were stored under `home\x\a.rs`.
    assert_eq!(
        uri_to_path("file:///home/x/a.rs"),
        PathBuf::from("/home/x/a.rs")
    );
}

#[test]
fn malformed_percent_escape_does_not_panic() {
    assert_eq!(uri_to_path("file:///a%zz%é"), PathBuf::from("/a%zz%é"));
    assert_eq!(uri_to_path("file:///a%4"), PathBuf::from("/a%4"));
}

#[test]
fn server_requests_are_answered_with_their_own_id() {
    let cfg = json!({ "id": 7, "method": "workspace/configuration",
                      "params": { "items": [{}, {}, {}] } });
    let r = reply_to_server_request(&cfg);
    assert_eq!(r["id"], 7);
    assert_eq!(r["result"], json!([null, null, null]));

    let reg = json!({ "id": "abc", "method": "client/registerCapability", "params": {} });
    let r = reply_to_server_request(&reg);
    assert_eq!(r["id"], "abc");
    assert!(r["result"].is_null());
}

#[test]
fn capabilities_advertise_every_request_the_client_makes() {
    let c = client_capabilities();
    for k in [
        "hover",
        "definition",
        "references",
        "rename",
        "codeAction",
        "formatting",
        "signatureHelp",
        "completion",
        "publishDiagnostics",
    ] {
        assert!(c["textDocument"].get(k).is_some(), "missing {k}");
    }
}

#[test]
fn push_and_pull_share_one_marker_parser() {
    let items = vec![
        json!({"severity": 1, "message": "boom", "source": "rustc",
               "range": {"start": {"line": 3, "character": 4}, "end": {"line": 3, "character": 9}}}),
        json!({"message": "zero width",
               "range": {"start": {"line": 0, "character": 2}, "end": {"line": 0, "character": 2}}}),
        json!({"severity": 2, "message": "no range"}),
    ];
    let m = parse_diagnostics(&items, "srv");
    assert_eq!((m[0].row, m[0].start_col, m[0].end_col), (3, 4, 9));
    assert_eq!(m[0].severity, DiagnosticSeverity::Error);
    assert_eq!(m[0].source, "rustc");
    // Zero-width ranges are widened so something is drawn; missing source falls back.
    assert_eq!((m[1].start_col, m[1].end_col), (2, 3));
    assert_eq!(m[1].severity, DiagnosticSeverity::Hint);
    assert_eq!(m[1].source, "srv");
    assert_eq!((m[2].row, m[2].start_col, m[2].end_col), (0, 0, 1));
}

fn rust_analyzer_on_path() -> bool {
    Command::new("rust-analyzer")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Real end-to-end: spawn rust-analyzer headless on a scratch crate, edit the
/// buffer through `did_change`, and check hover, go-to-definition,
/// signature help and diagnostics. Skipped when the server isn't installed.
#[test]
fn rust_analyzer_hover_definition_and_diagnostics() {
    if !rust_analyzer_on_path() {
        // Not installed: nothing to test against.
        return;
    }
    // Canonical: on macOS temp_dir() is under the /var -> /private/var symlink and
    // rust-analyzer publishes diagnostics under the resolved path.
    let raw = std::env::temp_dir().join(format!("lsp-ra-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&raw);
    std::fs::create_dir_all(raw.join("src")).unwrap();
    let dir = raw.canonicalize().unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"ra_probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    let src = "/// Adds two numbers.\npub fn add(a: i32, b: i32) -> i32 { a + b }\npub fn caller() -> i32 { add(1, 2) }\n";
    let file = dir.join("src").join("lib.rs");
    std::fs::write(&file, src).unwrap();

    let client = NativeLspClient::new("rust-analyzer", &[], &dir).unwrap();
    // Sent before the handshake finishes: must be queued, not lost.
    client.did_open(&file, "rust", src).unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(90);
    while !client.is_ready() && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    assert!(client.is_ready(), "initialize handshake never completed");

    // `add` inside `caller`, line 2 (0-based).
    let col = src.lines().nth(2).unwrap().find("add(").unwrap() + 1;
    let mut hover = None;
    let mut def = None;
    while std::time::Instant::now() < deadline && (hover.is_none() || def.is_none()) {
        if hover.is_none() {
            hover = client.request_hover(&file, 2, col);
        }
        if def.is_none() {
            def = client.request_definition(&file, 2, col);
        }
        thread::sleep(Duration::from_millis(500));
    }
    let hover = hover.expect("no hover result from rust-analyzer");
    assert!(
        format!("{} {} {}", hover.title, hover.signature, hover.docs).contains("add"),
        "hover did not mention `add`: {hover:?}"
    );
    let def = def.expect("no definition result from rust-analyzer");
    assert_eq!(
        def.row, 1,
        "definition should land on `pub fn add` (0-based line 1)"
    );
    assert_eq!(def.file_path.file_name(), file.file_name());

    let caller = src.lines().nth(2).unwrap();
    let second_arg = caller.find(", 2").unwrap() + 2;
    let help = client
        .request_signature_help(&file, 2, second_arg)
        .expect("no signature help from rust-analyzer");
    assert!(help.label.contains("add"), "{help:?}");
    let parameter = help
        .active_parameter
        .expect("second argument should be active");
    assert_eq!(&help.label[parameter], "b: i32");

    // An edit that introduces a type mismatch (`i32` fn returning a str) must produce a diagnostic.
    let broken = src.replace("a + b", "\"x\"");
    client.did_change(&file, &broken).unwrap();
    // Pull, as the editor's worker does after each didChange.
    client.pull_diagnostics(&file).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let mut diags = Vec::new();
    while std::time::Instant::now() < deadline && diags.is_empty() {
        diags = client.get_diagnostics(&file);
        if diags.is_empty() {
            let _ = client.pull_diagnostics(&file);
        }
    }
    assert!(
        diags
            .iter()
            .any(|d| d.severity == DiagnosticSeverity::Error && d.row == 1),
        "expected an error on line 1 after didChange, got {diags:?}"
    );

    drop(client);
    let _ = std::fs::remove_dir_all(&dir);
}
