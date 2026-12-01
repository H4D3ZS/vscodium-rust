//! Tests for the Lemonade patch agent.
use super::*;
use serde_json::json;

#[test]
fn parses_a_bare_json_object() {
    let patch = parse_patch(r#"{"path":"src/lib.rs","content":"fn main() {}"}"#, None).unwrap();
    assert_eq!(patch.relative_path, PathBuf::from("src/lib.rs"));
    assert_eq!(patch.content, "fn main() {}");
}

#[test]
fn parses_json_inside_a_markdown_fence() {
    // Small models emit fences no matter what the system prompt says.
    let reply = "Here is the fix:\n```json\n{\"path\":\"a.rs\",\"content\":\"x\"}\n```\nHope that helps!";
    let patch = parse_patch(reply, None).unwrap();
    assert_eq!(patch.relative_path, PathBuf::from("a.rs"));
}

#[test]
fn braces_inside_content_do_not_truncate_the_object() {
    // The naive "find first { and last }" approach breaks here, and
    // code content almost always contains braces.
    let reply = r#"{"path":"src/lib.rs","content":"fn main() { let x = {1}; }"}"#;
    let patch = parse_patch(reply, None).unwrap();
    assert_eq!(patch.content, "fn main() { let x = {1}; }");
}

#[test]
fn escaped_quotes_in_content_are_handled() {
    let reply = r#"{"path":"a.rs","content":"println!(\"hi {}\", x);"}"#;
    let patch = parse_patch(reply, None).unwrap();
    assert_eq!(patch.content, r#"println!("hi {}", x);"#);
}

#[test]
fn accepts_alternate_key_spellings() {
    for reply in [
        r#"{"file":"a.rs","code":"x"}"#,
        r#"{"file_path":"a.rs","contents":"x"}"#,
        r#"{"relative_path":"a.rs","new_content":"x"}"#,
    ] {
        let patch = parse_patch(reply, None).unwrap();
        assert_eq!(patch.relative_path, PathBuf::from("a.rs"), "{reply}");
        assert_eq!(patch.content, "x");
    }
}

#[test]
fn rejects_absolute_paths() {
    #[cfg(windows)]
    let evil = r#"{"path":"C:\\Windows\\System32\\drivers\\etc\\hosts","content":"x"}"#;
    #[cfg(not(windows))]
    let evil = r#"{"path":"/etc/passwd","content":"x"}"#;

    let err = parse_patch(evil, None).unwrap_err().to_string();
    assert!(
        err.contains("absolute") || err.contains("rooted"),
        "unexpected error: {err}"
    );
}

#[test]
fn rejects_paths_that_escape_the_workspace() {
    // The loop writes files, so this is the security boundary.
    let evil = r#"{"path":"../../../.ssh/authorized_keys","content":"ssh-rsa AAA"}"#;
    let err = parse_patch(evil, None).unwrap_err().to_string();
    assert!(err.contains("escaping"), "unexpected error: {err}");
}

#[test]
fn allows_dotdot_that_stays_inside_the_tree() {
    // `src/foo/../lib.rs` is still `src/lib.rs` — legitimate.
    let patch = parse_patch(r#"{"path":"src/foo/../lib.rs","content":"x"}"#, None).unwrap();
    assert!(patch.relative_path.to_string_lossy().contains("lib.rs"));
}

#[test]
fn normalizes_windows_separators() {
    let patch = parse_patch(r#"{"path":"src\\hw\\mbox.c","content":"x"}"#, None).unwrap();
    let shown = patch.relative_path.to_string_lossy().replace('\\', "/");
    assert_eq!(shown, "src/hw/mbox.c");
}

#[test]
fn reports_a_helpful_error_when_there_is_no_json() {
    let err = parse_patch("I cannot help with that.", None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("no JSON object"), "{err}");
    assert!(err.contains("I cannot help"), "error should quote the reply: {err}");
}

#[test]
fn reports_missing_fields_distinctly() {
    let err = parse_patch(r#"{"path":"a.rs"}"#, None).unwrap_err().to_string();
    assert!(err.contains("`content`"), "{err}");
    let err = parse_patch(r#"{"content":"x"}"#, None).unwrap_err().to_string();
    assert!(err.contains("`path`"), "{err}");
}

#[test]
fn extracts_content_from_an_openai_response() {
    let body = json!({
        "choices": [{ "message": { "role": "assistant", "content": "{\"path\":\"a.rs\"}" } }]
    });
    assert_eq!(
        extract_message_text(&body).unwrap(),
        "{\"path\":\"a.rs\"}"
    );
}

#[test]
fn falls_back_to_tool_call_arguments() {
    // A tool-calling model leaves `content` empty and puts the
    // payload in `arguments`.
    let body = json!({
        "choices": [{
            "message": {
                "role": "assistant",
                "content": "",
                "tool_calls": [{
                    "function": {
                        "name": "write_file",
                        "arguments": "{\"path\":\"a.rs\",\"content\":\"x\"}"
                    }
                }]
            }
        }]
    });
    let text = extract_message_text(&body).unwrap();
    let patch = parse_patch(&text, None).unwrap();
    assert_eq!(patch.relative_path, PathBuf::from("a.rs"));
}

#[test]
fn missing_choices_is_none_not_a_panic() {
    assert!(extract_message_text(&json!({})).is_none());
    assert!(extract_message_text(&json!({ "choices": [] })).is_none());
}

#[test]
fn workspace_root_confines_writes() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();

    let ok = parse_patch(
        r#"{"path":"src/lib.rs","content":"x"}"#,
        Some(dir.path()),
    );
    assert!(ok.is_ok(), "{:?}", ok.err());

    let escaped = parse_patch(
        r#"{"path":"../outside.rs","content":"x"}"#,
        Some(dir.path()),
    );
    assert!(escaped.is_err());
}
