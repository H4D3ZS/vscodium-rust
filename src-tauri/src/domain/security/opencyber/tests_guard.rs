use super::engagement::{self, ENGAGEMENT_FILE, TEMPLATE};
use super::evidence;
use super::guard::ScopeGuard;
use serde_json::{json, Value};
use std::path::Path;

pub(super) const ID: &str = "eng_20261201_0123456789abcdef0123456789abcdef";

pub(super) fn toml_for(id: &str, authorized: bool) -> String {
    format!(
        "engagement_id = \"{id}\"\nprogram = \"Acme VDP\"\nauthorized = {authorized}\n\
         in_scope = [\"*.example.com\", \"10.0.0.0/24\"]\n\
         out_of_scope = [\"admin.example.com\"]\n"
    )
}

pub(super) fn write_engagement(ws: &Path, text: &str) -> String {
    std::fs::create_dir_all(ws.join(".opencyber")).unwrap();
    std::fs::write(ws.join(ENGAGEMENT_FILE), text).unwrap();
    engagement::parse(text)
        .map(|l| l.digest)
        .unwrap_or_default()
}

pub(super) fn call(
    guard: &ScopeGuard,
    ws: &Path,
    tool: &str,
    args: Value,
) -> Result<Value, String> {
    guard.authorize(&engagement::load(ws), ws, tool, args)
}

/// A workspace with an authorized and operator-approved engagement.
pub(super) fn approved() -> (tempfile::TempDir, ScopeGuard) {
    let ws = tempfile::tempdir().unwrap();
    let digest = write_engagement(ws.path(), &toml_for(ID, true));
    let guard = ScopeGuard::default();
    guard.approve(ws.path(), &digest).unwrap();
    (ws, guard)
}

pub(super) fn exec(tool: &str, argv: &[&str]) -> Value {
    json!({ "tool": tool, "engagement_id": "eng_model_made_this_up", "arguments": argv })
}

#[test]
fn missing_engagement_refuses_every_tool() {
    let ws = tempfile::tempdir().unwrap();
    for tool in [
        "oc_catalog",
        "oc_doctor",
        "oc_engagement_create",
        "oc_http_request",
    ] {
        let err = call(&ScopeGuard::default(), ws.path(), tool, json!({})).unwrap_err();
        assert!(err.contains("no engagement file"), "{err}");
    }
}

#[test]
fn unacknowledged_engagement_is_refused_and_cannot_be_approved() {
    let ws = tempfile::tempdir().unwrap();
    let digest = write_engagement(ws.path(), &toml_for(ID, false));
    let guard = ScopeGuard::default();
    assert!(guard.approve(ws.path(), &digest).is_err());
    let err = call(&guard, ws.path(), "oc_catalog", json!({})).unwrap_err();
    assert!(err.contains("not acknowledged"), "{err}");
}

#[test]
fn file_flag_alone_is_not_enough_and_edits_revoke_approval() {
    let ws = tempfile::tempdir().unwrap();
    let digest = write_engagement(ws.path(), &toml_for(ID, true));
    let guard = ScopeGuard::default();
    // What an agent with file-write tools could achieve on its own.
    let err = call(&guard, ws.path(), "oc_catalog", json!({})).unwrap_err();
    assert!(err.contains("not approved"), "{err}");

    guard.approve(ws.path(), &digest).unwrap();
    assert!(call(&guard, ws.path(), "oc_catalog", json!({})).is_ok());

    let widened = toml_for(ID, true).replace("*.example.com", "*.victim.net");
    write_engagement(ws.path(), &widened);
    assert!(call(&guard, ws.path(), "oc_catalog", json!({})).is_err());
    // Approving what was on screen before the swap must fail.
    assert!(guard.approve(ws.path(), &digest).is_err());
}

#[test]
fn revoke_and_other_workspaces_are_not_approved() {
    let (ws, guard) = approved();
    let other = tempfile::tempdir().unwrap();
    write_engagement(other.path(), &toml_for(ID, true));
    assert!(call(&guard, other.path(), "oc_catalog", json!({})).is_err());
    guard.revoke(ws.path());
    assert!(call(&guard, ws.path(), "oc_catalog", json!({})).is_err());
}

#[test]
fn typos_and_empty_scope_fail_to_load() {
    assert!(engagement::parse(&toml_for(ID, true).replace("out_of_scope", "out_of_scop")).is_err());
    assert!(engagement::parse(TEMPLATE).is_err());
    assert!(engagement::parse(&toml_for("../../etc", true)).is_err());
}

#[test]
fn template_is_unauthorized_and_never_overwrites() {
    let ws = tempfile::tempdir().unwrap();
    engagement::write_template(ws.path()).unwrap();
    assert!(TEMPLATE.contains("\nauthorized = false\n"));
    assert!(engagement::write_template(ws.path()).is_err());
}

#[tokio::test]
async fn refused_calls_never_reach_the_server_and_both_outcomes_are_logged() {
    let (ws, guard) = approved();
    let bad = exec("oc_nmap", &["8.8.8.8"]);
    let refused = guard
        .run(Some(ws.path()), "oc_execute", bad, |_| async {
            panic!("a refused call must not be sent")
        })
        .await
        .unwrap_err()
        .to_string();
    assert!(refused.contains("OpenCyber guard refused") && refused.contains("8.8.8.8"));

    let good = exec("oc_nmap", &["10.0.0.5"]);
    let reply = json!({ "structuredContent": { "ok": true, "evidence": { "id": "oc_ev_1" } } });
    let sent = reply.clone();
    guard
        .run(Some(ws.path()), "oc_execute", good, |_| async { Ok(sent) })
        .await
        .unwrap();

    let log = evidence::recent(ws.path(), ID, 10);
    assert_eq!(log.len(), 2);
    assert_eq!(
        (&log[0]["outcome"], &log[1]["outcome"]),
        (&json!("ok"), &json!("refused"))
    );
    assert_eq!(log[0]["result"]["evidence"]["id"], "oc_ev_1");
    assert!(guard
        .run(None, "oc_catalog", json!({}), |_| async { Ok(reply) })
        .await
        .is_err());
}
