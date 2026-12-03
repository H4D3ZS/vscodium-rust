use super::super::registry::AgentSpec;
use super::*;
use std::collections::BTreeMap;

fn spec(id: &str) -> AgentSpec {
    AgentSpec {
        id: id.into(),
        name: id.into(),
        command: "claude-code-acp".into(),
        args: vec![],
        env: BTreeMap::new(),
        install_hint: None,
    }
}

fn sub(id: &str, dir: &str) -> ClaudeProfile {
    ClaudeProfile {
        id: id.into(),
        name: id.into(),
        auth: ProfileAuth::Subscription {
            config_dir: dir.into(),
        },
        model: None,
    }
}

fn api(id: &str, var: &str) -> ClaudeProfile {
    ClaudeProfile {
        id: id.into(),
        name: id.into(),
        auth: ProfileAuth::ApiKeyEnv { var: var.into() },
        model: None,
    }
}

fn at(secs: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
}

fn tmp(name: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    let unique = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    p.push(format!("vscodium_profiles_{name}_{unique}.json"));
    p
}

#[test]
fn subscription_env_sets_config_dir() {
    let env = sub("p", "/home/me/.claude-work").spawn_env(|_| None);
    assert_eq!(
        env.get("CLAUDE_CONFIG_DIR").map(String::as_str),
        Some("/home/me/.claude-work")
    );
    assert!(!env.contains_key("ANTHROPIC_API_KEY"));
}

#[test]
fn api_key_env_reads_host_and_never_stores_key() {
    let p = api("work", "ANTHROPIC_API_KEY_WORK");
    let env = p.spawn_env(|v| (v == "ANTHROPIC_API_KEY_WORK").then(|| "sk-secret-123".to_string()));
    assert_eq!(
        env.get("ANTHROPIC_API_KEY").map(String::as_str),
        Some("sk-secret-123")
    );
    // The profile itself carries only the variable name, not the key.
    let json = serde_json::to_string(&p).unwrap();
    assert!(json.contains("ANTHROPIC_API_KEY_WORK"));
    assert!(!json.contains("sk-secret-123"));
}

#[test]
fn api_key_env_missing_var_yields_no_key() {
    let env = api("work", "NOPE").spawn_env(|_| None);
    assert!(env.is_empty());
}

#[test]
fn model_override_is_injected() {
    let mut p = sub("p", "/d");
    p.model = Some("claude-opus-4-8".into());
    let env = p.spawn_env(|_| None);
    assert_eq!(
        env.get("ANTHROPIC_MODEL").map(String::as_str),
        Some("claude-opus-4-8")
    );
}

#[test]
fn apply_only_touches_claude_code_spec() {
    let mut store = ProfileStore {
        profiles: vec![sub("personal", "/d/personal")],
        active: Some("personal".into()),
        ..Default::default()
    };
    let mut other = spec("codex");
    store.apply(&mut other, |_| None, at(10));
    assert!(other.env.is_empty(), "non-claude agent must be untouched");

    let mut claude = spec(CLAUDE_CODE_ID);
    store.apply(&mut claude, |_| None, at(10));
    assert_eq!(
        claude.env.get("CLAUDE_CONFIG_DIR").map(String::as_str),
        Some("/d/personal")
    );
}

#[test]
fn apply_on_empty_store_is_a_no_op() {
    let mut store = ProfileStore::default();
    let mut claude = spec(CLAUDE_CODE_ID);
    store.apply(&mut claude, |_| None, at(10));
    assert!(claude.env.is_empty());
}

#[test]
fn limited_active_is_kept_when_auto_switch_off() {
    let mut store = ProfileStore {
        profiles: vec![sub("a", "/d/a"), sub("b", "/d/b")],
        active: Some("a".into()),
        auto_switch_on_limit: false,
        ..Default::default()
    };
    store.note_limit(at(0), Duration::from_secs(3600));
    // Auto-switch off: resolve still returns the (limited) active profile.
    assert_eq!(store.resolve_active(at(60)), Some("a".into()));
    assert_eq!(store.active.as_deref(), Some("a"));
}

#[test]
fn limited_active_fails_over_when_auto_switch_on() {
    let mut store = ProfileStore {
        profiles: vec![sub("a", "/d/a"), sub("b", "/d/b")],
        active: Some("a".into()),
        auto_switch_on_limit: true,
        ..Default::default()
    };
    store.note_limit(at(0), Duration::from_secs(3600));
    // Within cooldown, rotate to the next un-limited profile and make it active.
    assert_eq!(store.resolve_active(at(60)), Some("b".into()));
    assert_eq!(store.active.as_deref(), Some("b"));
    // After the cooldown, `a` is available again (but `b` stays active).
    assert_eq!(store.resolve_active(at(4000)), Some("b".into()));
}

#[test]
fn note_turn_counts_against_active_profile() {
    let mut store = ProfileStore {
        profiles: vec![sub("a", "/d/a")],
        active: Some("a".into()),
        ..Default::default()
    };
    store.note_turn();
    store.note_turn();
    assert_eq!(store.usage.get("a").map(|u| u.turns), Some(2));
}

#[test]
fn save_then_load_round_trips() {
    let store = ProfileStore {
        profiles: vec![sub("personal", "/d/p"), api("work", "WORK_KEY")],
        active: Some("personal".into()),
        auto_switch_on_limit: true,
        ..Default::default()
    };
    let path = tmp("roundtrip");
    store.save(&path).unwrap();
    let loaded = ProfileStore::load(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(store, loaded);
}

#[test]
fn load_missing_file_is_default() {
    let path = tmp("absent");
    assert_eq!(ProfileStore::load(&path).unwrap(), ProfileStore::default());
}

#[test]
fn usage_limit_matcher() {
    for s in [
        "Agent error: usage limit reached",
        "HTTP 429 Too Many Requests",
        "rate limit exceeded",
        "You have exceeded your quota",
        "limit will reset at 5pm",
    ] {
        assert!(is_usage_limit(s), "should match: {s}");
    }
    for s in ["Agent error: connection refused", "file not found"] {
        assert!(!is_usage_limit(s), "should not match: {s}");
    }
}
