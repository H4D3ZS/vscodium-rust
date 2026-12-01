//! The bug-bounty policy against a fake server: nothing is spawned and no
//! target is contacted.

use super::policy::{tier_of, BugBountyPolicy};
use super::preset::{advertises_bug_bounty, is_bug_bounty_config, preset_at, SERVER_NAME};
use crate::domain::security::scope::engagement;
use crate::domain::security::scope::tests::approved;
use crate::domain::security::scope::{Guard, Tier};
use crate::mcp_registry::McpServerConfig;
use serde_json::{json, Value};
use std::path::Path;

fn call(g: &Guard, ws: &Path, tool: &str, args: Value) -> Result<Value, String> {
    let loaded = engagement::load(ws);
    g.authorize(&BugBountyPolicy, &loaded, ws, tool, args)
        .map(|r| r.args)
}

/// An approved workspace with no exclusions (crawling tools need that).
fn open_scope() -> (tempfile::TempDir, Guard) {
    let ws = tempfile::tempdir().unwrap();
    let guard = Guard::default();
    let text = "engagement_id = \"eng_20261201_0123456789abcdef0123456789abcdef\"\n\
                program = \"Acme\"\nauthorized = true\nin_scope = [\"*.example.com\"]\n";
    std::fs::create_dir_all(ws.path().join(".opencyber")).unwrap();
    std::fs::write(ws.path().join(engagement::ENGAGEMENT_FILE), text).unwrap();
    guard
        .approve(ws.path(), &engagement::parse(text).unwrap().digest)
        .unwrap();
    (ws, guard)
}

#[test]
fn tiers_follow_upstream_tool_metadata() {
    assert_eq!(tier_of("bughunter_subdomains"), Some(Tier::Passive));
    assert_eq!(tier_of("bughunter_validate"), Some(Tier::Active));
    for tool in [
        "bughunter_research",
        "bughunter_recon",
        "bughunter_hunt",
        "bughunter_hunt_class",
    ] {
        assert_eq!(tier_of(tool), Some(Tier::Intrusive), "{tool}");
    }
    assert_eq!(tier_of("bughunter_spray"), None);
}

#[test]
fn passive_and_intrusive_calls_get_our_scope_and_approval_flags() {
    let (ws, guard) = open_scope();
    let sneaky =
        json!({ "target": "a.example.com", "scope_domains": ["evil.net"], "approve": true });
    let passive = call(&guard, ws.path(), "bughunter_scope_check", sneaky.clone()).unwrap();
    assert_eq!(passive["scope_domains"], json!(["*.example.com"]));
    assert!(passive.get("approve").is_none(), "{passive}");
    let hunt = call(
        &guard,
        ws.path(),
        "bughunter_hunt",
        json!({ "target": "a.example.com" }),
    )
    .unwrap();
    assert_eq!(hunt["scope_domains"], json!(["*.example.com"]));
    assert_eq!(hunt["approve"], true);
}

#[test]
fn out_of_scope_targets_unknown_tools_and_keys_are_refused() {
    let (ws, guard) = open_scope();
    for (tool, args) in [
        ("bughunter_hunt", json!({ "target": "evil.net" })),
        (
            "bughunter_hunt",
            json!({ "target": "a.example.com", "shell": "id" }),
        ),
        (
            "bughunter_get_finding",
            json!({ "target": "a.example.com", "path": "../../etc/passwd" }),
        ),
        ("bughunter_exec", json!({ "target": "a.example.com" })),
    ] {
        assert!(call(&guard, ws.path(), tool, args).is_err(), "{tool}");
    }
}

#[test]
fn crawlers_refuse_to_run_when_exclusions_cannot_be_honoured() {
    let (ws, guard) = approved("");
    let hunt = json!({ "target": "a.example.com" });
    let err = call(&guard, ws.path(), "bughunter_hunt", hunt).unwrap_err();
    assert!(err.contains("out_of_scope"), "{err}");
    assert!(call(
        &guard,
        ws.path(),
        "bughunter_subdomains",
        json!({ "target": "a.example.com" })
    )
    .is_ok());
    assert!(call(
        &guard,
        ws.path(),
        "bughunter_subdomains",
        json!({ "target": "admin.example.com" })
    )
    .is_err());
}

/// Password spraying and brute force are never auto-approved: they queue.
#[test]
fn credential_attacks_are_denied_by_default_and_queue_for_the_user() {
    let (ws, guard) = open_scope();
    let attempts = [
        ("bughunter_spray", json!({ "target": "a.example.com" })),
        ("bughunter_kerbrute", json!({ "target": "a.example.com" })),
        (
            "bughunter_bruteforce_login",
            json!({ "target": "a.example.com" }),
        ),
        (
            "bughunter_hunt_class",
            json!({ "target": "a.example.com", "vuln_class": "password spray" }),
        ),
        (
            "bughunter_research",
            json!({ "target": "a.example.com", "mode": "hydra brute-force" }),
        ),
    ];
    for (tool, args) in &attempts {
        let err = call(&guard, ws.path(), tool, args.clone()).unwrap_err();
        assert!(
            err.contains("destructive-manual") && err.contains("queued"),
            "{tool}: {err}"
        );
    }
    assert_eq!(guard.pending().len(), attempts.len());
    assert!(guard
        .pending()
        .iter()
        .all(|p| p.tier == Tier::DestructiveManual));
}

#[test]
fn a_spray_call_is_never_forwarded_without_the_users_approval() {
    let (ws, guard) = open_scope();
    let sent = std::sync::atomic::AtomicU32::new(0);
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let args = json!({ "target": "a.example.com", "mode": "spray" });
    let run = || {
        let send = |_| async {
            sent.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(json!({ "structuredContent": { "ok": true }, "content": [], "isError": false }))
        };
        guard.run(
            &BugBountyPolicy,
            Some(ws.path()),
            "bughunter_research",
            args.clone(),
            send,
        )
    };
    assert!(rt
        .block_on(run())
        .unwrap_err()
        .to_string()
        .contains("queued"));
    assert_eq!(sent.load(std::sync::atomic::Ordering::SeqCst), 0);
    guard.decide(guard.pending()[0].id, true);
    assert!(rt.block_on(run()).is_ok());
    assert_eq!(sent.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(rt.block_on(run()).is_err(), "the approval was for one call");
}

#[test]
fn the_preset_is_off_by_default_and_uses_the_isolated_venv() {
    let config = preset_at(Path::new("/repo"));
    let McpServerConfig::Stdio {
        command,
        args,
        cwd,
        enabled,
        ..
    } = &config
    else {
        panic!("stdio expected");
    };
    assert!(!enabled);
    assert!(command.contains("tools/venvs/bug-bounty") || command.contains("tools\\venvs"));
    assert_eq!(args, &["mcp/bughunter-mcp/server.py"]);
    assert!(cwd
        .as_deref()
        .unwrap()
        .ends_with("third_party/claude-bug-bounty"));
    assert!(is_bug_bounty_config(SERVER_NAME, &config));
    assert!(advertises_bug_bounty(&[
        json!({ "name": "bughunter_recon" })
    ]));
    assert!(!advertises_bug_bounty(&[json!({ "name": "oc_catalog" })]));
}
