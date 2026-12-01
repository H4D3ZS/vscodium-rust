//! ACP permission routing and the external-agent opt-in. Fakes only.

use super::events::AcpEvent;
use super::external::{catalog, opted_in, set_opted_in};
use super::handlers::Shared;
use super::registry::{all_agents, presets};
use super::target_guard;
use agent_client_protocol::v1::schema as acp;
use tokio::sync::{mpsc, oneshot::error::TryRecvError};

fn permission_request() -> acp::RequestPermissionRequest {
    let fields = acp::ToolCallUpdateFields::new().title("Run nmap -sS 203.0.113.9");
    acp::RequestPermissionRequest::new(
        "s1".to_string(),
        acp::ToolCallUpdate::new("t1", fields),
        vec![
            acp::PermissionOption::new("yes", "Allow", acp::PermissionOptionKind::AllowOnce),
            acp::PermissionOption::new("no", "Deny", acp::PermissionOptionKind::RejectOnce),
        ],
    )
}

fn shared() -> (Shared, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    (Shared::new(dir.path().canonicalize().unwrap()), dir)
}

/// With nobody to ask, the answer is "cancelled", never a selected option.
#[test]
fn a_permission_request_with_no_turn_in_flight_is_cancelled() {
    let (shared, _dir) = shared();
    let mut rx = shared.begin_permission(&permission_request());
    assert_eq!(rx.try_recv(), Ok(None));
}

/// With a turn in flight it waits for the user: nothing answers it for them.
#[test]
fn a_permission_request_waits_for_the_user_and_never_self_approves() {
    let (shared, _dir) = shared();
    let (tx, mut events) = mpsc::unbounded_channel();
    *shared.sink.lock().unwrap() = Some(tx);
    let mut rx = shared.begin_permission(&permission_request());
    assert_eq!(rx.try_recv(), Err(TryRecvError::Empty), "must not resolve on its own");
    let AcpEvent::Permission(prompt) = events.try_recv().unwrap() else {
        panic!("the prompt must reach the UI");
    };
    assert!(prompt.options.iter().any(|o| !o.allow), "a deny option is offered");
    assert_eq!(rx.try_recv(), Err(TryRecvError::Empty), "showing the prompt is not consent");

    // Cancelling the turn denies instead of approving.
    shared.cancel_permissions();
    assert_eq!(rx.try_recv(), Ok(None));
}

#[test]
fn only_the_users_choice_selects_an_option() {
    let (shared, _dir) = shared();
    let (tx, mut events) = mpsc::unbounded_channel();
    *shared.sink.lock().unwrap() = Some(tx);
    let mut rx = shared.begin_permission(&permission_request());
    let AcpEvent::Permission(prompt) = events.try_recv().unwrap() else { panic!("prompt") };
    shared.resolve_permission(prompt.id, Some("no".into()));
    assert_eq!(rx.try_recv(), Ok(Some("no".into())));
}

#[test]
fn cyberstrike_is_opt_in_external_and_not_a_builtin_preset() {
    let entry = catalog().into_iter().find(|a| a.spec.id == "cyberstrike").unwrap();
    assert_eq!((entry.spec.command.as_str(), entry.spec.args.as_slice()), ("cyberstrike", ["acp".to_string()].as_slice()));
    assert_eq!(entry.license, "AGPL-3.0-only");
    assert!(entry.notice.contains("AGPL") && entry.notice.contains("installed by you"));
    assert!(presets().iter().all(|p| p.id != "cyberstrike"));

    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("acp_agents.json");
    std::fs::write(&config, r#"{ "agents": [] }"#).unwrap();
    let has = |c: &std::path::Path| all_agents(c).unwrap().iter().any(|a| a.id == "cyberstrike");
    assert!(!has(&config), "off by default");
    set_opted_in(&config, "cyberstrike", true).unwrap();
    assert_eq!(opted_in(&config), ["cyberstrike"]);
    assert!(has(&config));
    set_opted_in(&config, "cyberstrike", false).unwrap();
    assert!(!has(&config));
    assert!(set_opted_in(&config, "claude-code", true).is_err());
}

#[test]
fn terminal_commands_naming_out_of_scope_targets_are_blocked() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path();
    let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // No engagement file: nothing to enforce.
    assert!(target_guard::check(ws, "curl", &args(&["https://anything.net/"])).is_ok());

    std::fs::create_dir_all(ws.join(".opencyber")).unwrap();
    let text = "program = \"Acme\"\nauthorized = true\nin_scope = [\"*.example.com\", \"203.0.113.0/24\"]\n\
                out_of_scope = [\"admin.example.com\"]\n";
    std::fs::write(ws.join(".opencyber/engagement.toml"), text).unwrap();
    for ok in [
        args(&["https://api.example.com/v1"]),
        args(&["-sS", "203.0.113.9"]),
        args(&["http://127.0.0.1:8080/"]),
        args(&["build", "--release"]),
    ] {
        assert!(target_guard::check(ws, "tool", &ok).is_ok(), "{ok:?}");
    }
    for bad in [
        args(&["https://evil.net/x"]),
        args(&["--url=https://admin.example.com/"]),
        args(&["198.51.100.7"]),
        args(&["-H", "Host: x", "http://a.example.com@evil.net/"]),
    ] {
        let err = target_guard::check(ws, "curl", &bad).unwrap_err();
        assert!(err.contains("blocked"), "{bad:?}: {err}");
    }
}

#[test]
fn create_terminal_enforces_the_engagement_before_spawning() {
    let (shared, dir) = shared();
    std::fs::create_dir_all(dir.path().join(".opencyber")).unwrap();
    let text = "program = \"Acme\"\nauthorized = true\nin_scope = [\"*.example.com\"]\n";
    std::fs::write(dir.path().join(".opencyber/engagement.toml"), text).unwrap();
    let req = acp::CreateTerminalRequest::new("s1".to_string(), "curl").args(vec!["https://evil.net/".into()]);
    let err = shared.create_terminal(&req).unwrap_err();
    assert!(err.contains("blocked"), "{err}");
}
