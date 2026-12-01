use super::evidence::{self, MAX_FILE_BYTES, MAX_RESULT_BYTES, ROTATIONS};
use super::tests_guard::{toml_for, write_engagement, ID};
use serde_json::{json, Value};

#[test]
fn records_round_trip_as_jsonl_newest_first() {
    let ws = tempfile::tempdir().unwrap();
    for n in 0..3 {
        let result = json!({ "ok": true, "n": n });
        assert!(evidence::record(
            ws.path(),
            ID,
            "oc_nmap",
            "ok",
            &json!({}),
            &result
        ));
    }
    let path = evidence::dir(ws.path(), ID).join("evidence.jsonl");
    assert!(path.starts_with(ws.path().join(".opencyber/evidence")));
    assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 3);
    let recent = evidence::recent(ws.path(), ID, 2);
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0]["result"]["n"], 2);
    assert_eq!(recent[0]["truncated"], false);
    let ignore = std::fs::read_to_string(ws.path().join(".opencyber/.gitignore")).unwrap();
    assert_eq!(ignore, "evidence/\n");
}

#[test]
fn credentials_in_requests_are_redacted() {
    let ws = tempfile::tempdir().unwrap();
    let args = json!({
        "headers": { "Authorization": "Bearer s3cret", "Accept": "*/*" },
        "arguments": ["-H", "Cookie: session=s3cret", "-H=X-API-Key: s3cret"],
    });
    evidence::record(ws.path(), ID, "oc_http_request", "ok", &args, &Value::Null);
    let saved = evidence::recent(ws.path(), ID, 1)[0]["arguments"].to_string();
    assert!(!saved.contains("s3cret"), "{saved}");
    assert!(saved.contains("*/*") && saved.contains("[redacted]"));
}

#[test]
fn oversized_results_are_truncated_on_a_char_boundary() {
    let ws = tempfile::tempdir().unwrap();
    let huge = json!({ "stdout": "é".repeat(MAX_RESULT_BYTES) });
    evidence::record(ws.path(), ID, "oc_nmap", "ok", &json!({}), &huge);
    let saved = &evidence::recent(ws.path(), ID, 1)[0];
    assert_eq!(saved["truncated"], true);
    assert!(saved["result"]["preview"].as_str().unwrap().len() <= MAX_RESULT_BYTES);
    assert!(saved["result"]["original_bytes"].as_u64().unwrap() > MAX_RESULT_BYTES as u64);
}

#[test]
fn files_rotate_and_total_size_stays_bounded() {
    let ws = tempfile::tempdir().unwrap();
    let record = json!({ "blob": "x".repeat(MAX_FILE_BYTES as usize / 2) });
    for _ in 0..10 {
        evidence::append(ws.path(), ID, &record).unwrap();
    }
    let files: Vec<u64> = std::fs::read_dir(evidence::dir(ws.path(), ID))
        .unwrap()
        .map(|f| f.unwrap().metadata().unwrap().len())
        .collect();
    assert_eq!(files.len(), ROTATIONS as usize + 1);
    assert!(files.iter().all(|len| *len <= MAX_FILE_BYTES));
}

#[test]
fn unsafe_ids_cannot_escape_the_evidence_directory() {
    let ws = tempfile::tempdir().unwrap();
    for id in ["", "../../x", "a/b", ".."] {
        assert_eq!(
            evidence::dir(ws.path(), id),
            ws.path().join(".opencyber/evidence/unassigned")
        );
    }
}

#[cfg(unix)]
#[test]
fn symlinked_evidence_directory_is_refused() {
    let ws = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write_engagement(ws.path(), &toml_for(ID, true));
    std::os::unix::fs::symlink(outside.path(), ws.path().join(".opencyber/evidence")).unwrap();
    assert!(!evidence::record(
        ws.path(),
        ID,
        "oc_nmap",
        "ok",
        &json!({}),
        &Value::Null
    ));
    assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn envelope_is_taken_from_structured_or_text_content() {
    let structured = json!({ "structuredContent": { "ok": false }, "content": [] });
    assert_eq!(evidence::outcome_of(&structured), "error");
    let text = json!({ "content": [{ "type": "text", "text": "{\"ok\":true}" }] });
    assert_eq!(evidence::envelope_of(&text)["ok"], true);
    assert_eq!(
        evidence::outcome_of(&json!({ "isError": true, "content": [] })),
        "error"
    );
}
