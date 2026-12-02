//! Unit and in-process round-trip tests for the ACP client and server.

use super::backend::{run_turn, AgentBackend};
use super::echo::EchoBackend;
use super::events::{AcpEvent, StopKind};
use super::fs::resolve_in_root;
use super::registry::{all_agents, presets, resolve_binary, AcpError, AgentSpec};
use super::{server, AcpBackend};
use agent_client_protocol::v1::schema as acp;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::{Agent, Channel, Client};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::mpsc;

fn temp_root() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir")
}

#[test]
fn fs_scope_allows_inside_and_rejects_escapes() {
    let dir = temp_root();
    let root = dir.path();
    let nested = resolve_in_root(root, Path::new("new/dir/file.txt")).unwrap();
    assert!(nested.ends_with("new/dir/file.txt"), "{nested:?}");
    assert!(resolve_in_root(root, &root.join("a.txt")).is_ok());
    assert!(resolve_in_root(root, Path::new("../escape.txt")).is_err());
    assert!(resolve_in_root(root, Path::new("a/../../escape.txt")).is_err());
    assert!(resolve_in_root(root, Path::new("/etc/passwd")).is_err());
}

#[cfg(unix)]
#[test]
fn fs_scope_rejects_symlink_escape() {
    let (dir, outside) = (temp_root(), temp_root());
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
    assert!(resolve_in_root(dir.path(), Path::new("link/secret.txt")).is_err());
}

#[test]
fn presets_use_native_acp_entry_points() {
    let presets = presets();
    let find = |id| presets.iter().find(|agent| agent.id == id).unwrap();
    assert_eq!(find("goose").args, ["acp"]);
    assert_eq!(find("grok-build").args, ["--no-auto-update", "agent", "stdio"]);
    assert_eq!(find("codewhale").args, ["serve", "--acp"]);
    assert_eq!(find("basis").args, ["serve", "--acp"]);
    assert_eq!(find("codex").command, "cmux-codex-acp");
    assert_eq!(presets.len(), 5);
}

#[test]
fn user_config_overrides_and_extends_presets() {
    let dir = temp_root();
    let cfg = dir.path().join("acp_agents.json");
    std::fs::write(
        &cfg,
        r#"{"agents":[{"id":"goose","name":"My Goose","command":"goose","args":["acp"]},
                      {"id":"mine","name":"Mine","command":"mine","env":{"K":"V"}}]}"#,
    )
    .unwrap();
    let agents = all_agents(&cfg).unwrap();
    assert_eq!(agents.iter().find(|a| a.id == "goose").unwrap().name, "My Goose");
    assert_eq!(agents.iter().find(|a| a.id == "mine").unwrap().env["K"], "V");
    assert_eq!(agents.len(), presets().len() + 1);
    assert_eq!(all_agents(&dir.path().join("missing.json")).unwrap().len(), presets().len());
}

#[test]
fn missing_binary_gives_actionable_error() {
    let spec = AgentSpec {
        id: "x".into(),
        name: "X".into(),
        command: "definitely-not-installed-acp-agent".into(),
        args: vec![],
        env: Default::default(),
        install_hint: Some("Install it with foo.".into()),
    };
    let err = resolve_binary(&spec).unwrap_err();
    assert!(matches!(err, AcpError::BinaryNotFound { .. }));
    let msg = err.to_string();
    assert!(msg.contains("definitely-not-installed-acp-agent") && msg.contains("Install it with foo."), "{msg}");
}

async fn collect_turn(backend: &dyn AgentBackend, text: &str) -> Vec<AcpEvent> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    run_turn(backend, text.into(), tx).await;
    let mut out = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        out.push(ev);
    }
    out
}

/// Client talking to this crate's own server over in-memory pipes.
#[tokio::test]
async fn client_server_round_trip_streams_updates() {
    let dir = temp_root();
    let (agent_side, client_side) = Channel::duplex();
    tokio::spawn(server::serve(Arc::new(EchoBackend), agent_side));
    let client = AcpBackend::connect("echo".into(), dir.path().into(), client_side).await.expect("connect");

    let events = collect_turn(&client, "hello").await;
    assert!(events.contains(&AcpEvent::Thought("thinking".into())), "{events:?}");
    assert!(events.contains(&AcpEvent::Text("echo: hello".into())), "{events:?}");
    let tool = events.iter().find_map(|e| match e {
        AcpEvent::Tool(t) if t.status == "completed" => Some(t.clone()),
        _ => None,
    });
    assert_eq!(tool.expect("completed tool call").output.as_deref(), Some("hello"));
    assert!(events.iter().any(|e| matches!(e, AcpEvent::Plan(p) if p[0].status == "completed")));
    assert_eq!(events.last(), Some(&AcpEvent::Done(StopKind::EndTurn)));

    let again = collect_turn(&client, "second").await;
    assert!(again.contains(&AcpEvent::Text("echo: second".into())));
}

/// A hand-rolled agent that exercises everything the client must serve.
async fn run_fake_agent(transport: Channel, workspace: PathBuf, outcome: mpsc::UnboundedSender<String>) {
    let _ = Agent
        .v1()
        .on_receive_request(
            async move |req: acp::InitializeRequest, responder, _cx| {
                responder.respond(acp::InitializeResponse::new(req.protocol_version))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_: acp::NewSessionRequest, responder, _cx| {
                responder.respond(acp::NewSessionResponse::new("fake-1"))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: acp::PromptRequest, responder, cx: ConnectionTo<Client>| {
                let (cx2, ws, out) = (cx.clone(), workspace.clone(), outcome.clone());
                cx.spawn(async move {
                    let report = fake_turn(&cx2, &req.session_id, &ws).await?;
                    let _ = out.send(report);
                    responder.respond(acp::PromptResponse::new(acp::StopReason::EndTurn))
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_to(transport)
        .await;
}

async fn fake_turn(
    cx: &ConnectionTo<Client>,
    session: &acp::SessionId,
    ws: &Path,
) -> Result<String, agent_client_protocol::Error> {
    let inside = ws.join("out/agent.txt");
    let wrote = cx.send_request(acp::WriteTextFileRequest::new(session.clone(), &inside, "from agent")).block_task().await;
    let escaped = cx
        .send_request(acp::WriteTextFileRequest::new(session.clone(), ws.join("../escape.txt"), "no"))
        .block_task()
        .await;
    let read = cx.send_request(acp::ReadTextFileRequest::new(session.clone(), &inside)).block_task().await;

    let fields = acp::ToolCallUpdateFields::new().title("Run rm -rf build");
    let perm_req = acp::RequestPermissionRequest::new(
        session.clone(),
        acp::ToolCallUpdate::new("t1", fields),
        vec![
            acp::PermissionOption::new("yes", "Allow", acp::PermissionOptionKind::AllowOnce),
            acp::PermissionOption::new("no", "Deny", acp::PermissionOptionKind::RejectOnce),
        ],
    );
    let perm = cx.send_request(perm_req).block_task().await?;
    let chosen = match perm.outcome {
        acp::RequestPermissionOutcome::Selected(s) => s.option_id.to_string(),
        _ => "cancelled".into(),
    };

    let term = cx.send_request(acp::CreateTerminalRequest::new(session.clone(), "echo").args(vec!["hi-from-term".into()])).block_task().await?;
    cx.send_request(acp::WaitForTerminalExitRequest::new(session.clone(), term.terminal_id.clone())).block_task().await?;
    let output = cx.send_request(acp::TerminalOutputRequest::new(session.clone(), term.terminal_id)).block_task().await?;

    Ok(format!(
        "wrote={} escaped_err={} read={:?} perm={chosen} term={}",
        wrote.is_ok(),
        escaped.is_err(),
        read.map(|r| r.content).map_err(|e| e.to_string()),
        output.output.trim()
    ))
}

#[tokio::test]
async fn client_serves_fs_terminal_and_permission_requests() {
    let dir = temp_root();
    let root = dir.path().canonicalize().unwrap();
    let (agent_side, client_side) = Channel::duplex();
    let (report_tx, mut report_rx) = mpsc::unbounded_channel();
    tokio::spawn(run_fake_agent(agent_side, root.clone(), report_tx));
    let client = Arc::new(AcpBackend::connect("fake".into(), root.clone(), client_side).await.expect("connect"));

    let (tx, mut rx) = mpsc::unbounded_channel();
    let turn = tokio::spawn({
        let client = client.clone();
        async move { run_turn(&*client, "go".into(), tx).await }
    });
    // Surface the permission prompt, then answer it as the UI would.
    let mut saw_prompt = false;
    while let Some(ev) = rx.recv().await {
        match ev {
            AcpEvent::Permission(p) => {
                if p.title.starts_with("Agent wants to run: echo") {
                    // Terminal creation goes through the same approval flow.
                    client.resolve_permission(p.id, Some("allow".into()));
                    continue;
                }
                assert_eq!(p.title, "Run rm -rf build");
                assert!(p.options.iter().any(|o| o.id == "yes" && o.allow));
                assert!(p.options.iter().any(|o| o.id == "no" && !o.allow));
                saw_prompt = true;
                client.resolve_permission(p.id, Some("yes".into()));
            }
            AcpEvent::Done(kind) => {
                assert_eq!(kind, StopKind::EndTurn);
                break;
            }
            AcpEvent::Error(e) => panic!("turn failed: {e}"),
            _ => {}
        }
    }
    turn.await.unwrap();
    assert!(saw_prompt, "permission prompt never reached the UI");
    let report = report_rx.recv().await.unwrap();
    assert_eq!(
        report,
        "wrote=true escaped_err=true read=Ok(\"from agent\") perm=yes term=hi-from-term"
    );
    assert_eq!(std::fs::read_to_string(root.join("out/agent.txt")).unwrap(), "from agent");
    assert!(!root.parent().unwrap().join("escape.txt").exists());
}

/// `link/..` is resolved by the OS through the link's target, not lexically.
#[cfg(unix)]
#[test]
fn fs_scope_rejects_parent_through_symlink() {
    let (dir, outside) = (temp_root(), temp_root());
    let deep = outside.path().join("a/b");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(outside.path().join("a/secret.txt"), "x").unwrap();
    std::os::unix::fs::symlink(&deep, dir.path().join("link")).unwrap();
    assert!(resolve_in_root(dir.path(), Path::new("link/../secret.txt")).is_err());
    assert!(resolve_in_root(dir.path(), Path::new("link/../new.txt")).is_err());
}
