//! Guard behaviour with a fake harness: no process is spawned and no target
//! is contacted.

use super::engagement::{self, LoadedEngagement, ENGAGEMENT_FILE};
use super::{evidence, Guard, HarnessPolicy, Reviewed, Scope, Tier};
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

pub(crate) const ID: &str = "eng_20261201_0123456789abcdef0123456789abcdef";

pub(crate) fn engagement_text(extra: &str) -> String {
    format!(
        "engagement_id = \"{ID}\"\nprogram = \"Acme VDP\"\nauthorized = true\n\
         in_scope = [\"*.example.com\", \"10.0.0.0/24\"]\n\
         out_of_scope = [\"admin.example.com\"]\n{extra}\n"
    )
}

/// A workspace with an authorized, operator-approved engagement.
pub(crate) fn approved(extra: &str) -> (tempfile::TempDir, Guard) {
    let ws = tempfile::tempdir().unwrap();
    let guard = Guard::default();
    write(ws.path(), &guard, extra);
    (ws, guard)
}

/// Rewrites the engagement file and approves the new version.
pub(crate) fn write(ws: &Path, guard: &Guard, extra: &str) {
    let text = engagement_text(extra);
    std::fs::create_dir_all(ws.join(".opencyber")).unwrap();
    std::fs::write(ws.join(ENGAGEMENT_FILE), &text).unwrap();
    guard
        .approve(ws, &engagement::parse(&text).unwrap().digest)
        .unwrap();
}

/// Tier chosen by the tool name; the target comes from `args.target`.
struct Fake;

impl HarnessPolicy for Fake {
    fn id(&self) -> &'static str {
        "fake"
    }

    fn label(&self) -> &'static str {
        "Fake"
    }

    fn review(
        &self,
        loaded: &LoadedEngagement,
        tool: &str,
        args: Value,
    ) -> Result<Reviewed, String> {
        let tier = match tool {
            "passive" => Tier::Passive,
            "active" => Tier::Active,
            "intrusive" => Tier::Intrusive,
            "destructive" => Tier::DestructiveManual,
            other => return Err(format!("unknown tool {other}")),
        };
        let target = args["target"].as_str().map(str::to_string);
        if let Some(t) = &target {
            loaded.scope.check(t)?;
        }
        Ok(Reviewed {
            args,
            tier,
            targets: target.into_iter().collect(),
        })
    }
}

fn call(g: &Guard, ws: &Path, tool: &str, args: Value) -> Result<Reviewed, String> {
    g.authorize(&Fake, &engagement::load(ws), ws, tool, args)
}

#[test]
fn old_engagement_files_still_parse_with_the_default_cap() {
    let loaded = engagement::parse(&engagement_text("")).unwrap();
    assert_eq!(loaded.engagement.max_tier, Tier::Intrusive);
    let extra = "max_tier = \"active\"\n[harness_tier]\nfake = \"passive\"";
    let loaded = engagement::parse(&engagement_text(extra)).unwrap();
    assert_eq!(loaded.engagement.cap_for("fake"), Tier::Passive);
    assert_eq!(loaded.engagement.cap_for("other"), Tier::Active);
    assert!(engagement::parse(&engagement_text("max_tier = \"nuclear\"")).is_err());
}

#[test]
fn tiers_order_from_passive_to_destructive_and_only_that_needs_approval() {
    assert!(Tier::Passive < Tier::Active && Tier::Active < Tier::Intrusive);
    assert!(Tier::Intrusive < Tier::DestructiveManual);
    assert!(
        Tier::DestructiveManual.needs_call_approval() && !Tier::Intrusive.needs_call_approval()
    );
    assert_eq!(Tier::DestructiveManual.default_rate_per_min(), 10);
}

#[test]
fn editing_the_engagement_file_invalidates_the_approval() {
    let (ws, guard) = approved("");
    assert!(call(
        &guard,
        ws.path(),
        "active",
        json!({ "target": "a.example.com" })
    )
    .is_ok());
    std::fs::write(ws.path().join(ENGAGEMENT_FILE), engagement_text("# edited")).unwrap();
    let err = call(
        &guard,
        ws.path(),
        "active",
        json!({ "target": "a.example.com" }),
    )
    .unwrap_err();
    assert!(err.contains("not approved"), "{err}");
}

#[test]
fn scope_is_enforced_and_exclusions_win() {
    let (ws, guard) = approved("");
    for target in ["admin.example.com", "evil.net", "example.com", "10.0.1.5"] {
        assert!(
            call(&guard, ws.path(), "active", json!({ "target": target })).is_err(),
            "{target}"
        );
    }
    assert!(call(&guard, ws.path(), "active", json!({ "target": "10.0.0.5" })).is_ok());
}

#[test]
fn the_tier_cap_refuses_louder_calls() {
    let (ws, guard) = approved("max_tier = \"active\"");
    assert!(call(&guard, ws.path(), "active", json!({})).is_ok());
    let err = call(&guard, ws.path(), "intrusive", json!({})).unwrap_err();
    assert!(err.contains("above this engagement's active cap"), "{err}");
    let (ws, guard) = approved("[harness_tier]\nfake = \"passive\"");
    assert!(call(&guard, ws.path(), "passive", json!({})).is_ok());
    assert!(call(&guard, ws.path(), "active", json!({})).is_err());
}

#[test]
fn destructive_calls_queue_and_are_allowed_once_per_approval() {
    let (ws, guard) = approved("max_tier = \"intrusive\"");
    let args = json!({ "target": "a.example.com", "password": "hunter2" });
    let err = call(&guard, ws.path(), "destructive", args.clone()).unwrap_err();
    assert!(err.contains("queued"), "{err}");
    assert!(call(&guard, ws.path(), "destructive", args.clone()).is_err());
    let pending = guard.pending();
    assert_eq!(pending.len(), 1, "an identical call is queued once");
    assert!(
        !pending[0].summary.contains("hunter2"),
        "{}",
        pending[0].summary
    );

    assert!(guard.decide(pending[0].id, true));
    let other = json!({ "target": "b.example.com" });
    assert!(
        call(&guard, ws.path(), "destructive", other).is_err(),
        "a grant covers one exact call"
    );
    assert!(call(&guard, ws.path(), "destructive", args.clone()).is_ok());
    assert!(
        call(&guard, ws.path(), "destructive", args.clone()).is_err(),
        "single use"
    );

    let id = guard
        .pending()
        .iter()
        .find(|p| p.summary.contains("a.example.com"))
        .unwrap()
        .id;
    assert!(guard.decide(id, false));
    assert!(
        call(&guard, ws.path(), "destructive", args).is_err(),
        "a denied call stays blocked"
    );
}

#[test]
fn a_grant_dies_with_the_approval_or_a_file_edit() {
    let (ws, guard) = approved("");
    let args = json!({ "target": "a.example.com" });
    call(&guard, ws.path(), "destructive", args.clone()).unwrap_err();
    guard.decide(guard.pending()[0].id, true);
    write(ws.path(), &guard, "# edited and re-approved");
    assert!(call(&guard, ws.path(), "destructive", args).is_err());
}

#[test]
fn rate_limit_is_per_target() {
    let (ws, guard) = approved("rate_limit_per_min = 2");
    let loaded = engagement::load(ws.path());
    let t0 = Instant::now();
    let at = |target: &str, now| {
        let args = json!({ "target": target });
        guard.authorize_at(&Fake, &loaded, ws.path(), "active", args, now)
    };
    assert!(at("a.example.com", t0).is_ok() && at("a.example.com", t0).is_ok());
    assert!(at("a.example.com", t0).unwrap_err().contains("rate limit"));
    assert!(at("b.example.com", t0).is_ok());
    assert!(at("a.example.com", t0 + Duration::from_secs(61)).is_ok());
}

#[test]
fn the_breaker_stops_a_failing_harness_before_it_sends() {
    let (ws, guard) = approved("breaker_threshold = 2");
    let sent = std::sync::atomic::AtomicU32::new(0);
    let run = || async {
        let send = |_| async {
            sent.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(json!({ "isError": true, "content": [] }))
        };
        guard
            .run(&Fake, Some(ws.path()), "active", json!({}), send)
            .await
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    for _ in 0..2 {
        assert!(rt.block_on(run()).is_ok());
    }
    let err = rt.block_on(run()).unwrap_err().to_string();
    assert!(err.contains("circuit breaker"), "{err}");
    assert_eq!(sent.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert!(guard.breaker_open("fake"));
    guard.reset_breaker("fake");
    assert!(rt.block_on(run()).is_ok());
}

#[test]
fn evidence_is_redacted_and_names_the_harness() {
    let ws = tempfile::tempdir().unwrap();
    let args = json!({ "target": "a.example.com", "password": "hunter2", "note": "Bearer tok123" });
    assert!(evidence::record_as(
        "fake",
        ws.path(),
        ID,
        "active",
        "ok",
        &args,
        &json!({})
    ));
    let saved = &evidence::recent(ws.path(), ID, 1)[0];
    assert_eq!(saved["harness"], "fake");
    let text = saved.to_string();
    assert!(
        !text.contains("hunter2") && !text.contains("tok123"),
        "{text}"
    );
}

#[test]
fn the_shared_matcher_handles_hosts_wildcards_cidrs_and_urls() {
    let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let inc = strings(&[
        "*.example.com",
        "198.51.100.0/24",
        "https://api.test.io/v1/",
    ]);
    let scope = Scope::new(&inc, &strings(&["dev.example.com", "198.51.100.9"])).unwrap();
    for ok in [
        "a.example.com",
        "198.51.100.8",
        "https://api.test.io/v1/users",
    ] {
        assert!(scope.check(ok).is_ok(), "{ok}");
    }
    for bad in [
        "example.com",
        "dev.example.com",
        "198.51.100.9",
        "https://api.test.io/v2/",
    ] {
        assert!(scope.check(bad).is_err(), "{bad}");
    }
    assert!(Scope::new(&strings(&["0.0.0.0/0"]), &[]).is_err());
}
