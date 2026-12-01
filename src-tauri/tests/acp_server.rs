//! Drives the real `vscodium-rust-acp` binary over stdio with this crate's ACP
//! client: initialize -> session/new -> session/prompt with streamed updates.
//! Uses the model-free echo backend, so no inference server is needed.
//! Run with: `cargo test --no-default-features --test acp_server`.
#![cfg(not(feature = "tauri"))]

use std::collections::BTreeMap;
use tokio::sync::mpsc;
use vscode_rust_app_lib::domain::acp::backend::run_turn;
use vscode_rust_app_lib::domain::acp::{AcpBackend, AcpEvent, AgentBackend, AgentSpec, StopKind};

fn spec(backend: &str) -> AgentSpec {
    AgentSpec {
        id: "vscodium-rust-acp".into(),
        name: "VSCodium Rust (ACP server)".into(),
        command: env!("CARGO_BIN_EXE_vscodium-rust-acp").into(),
        args: vec![],
        env: BTreeMap::from([("VSCODIUM_ACP_BACKEND".to_string(), backend.to_string())]),
        install_hint: None,
    }
}

#[tokio::test]
async fn server_binary_handshake_and_prompt_flow() {
    let dir = tempfile::tempdir().unwrap();
    let agent = AcpBackend::spawn(&spec("echo"), dir.path().into()).await.expect("initialize + session/new");

    let (tx, mut rx) = mpsc::unbounded_channel();
    run_turn(&agent, "ping".into(), tx).await;
    let mut events = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        events.push(ev);
    }
    assert!(events.contains(&AcpEvent::Text("echo: ping".into())), "{events:?}");
    assert!(events.iter().any(|e| matches!(e, AcpEvent::Tool(t) if t.status == "completed")), "{events:?}");
    assert!(events.iter().any(|e| matches!(e, AcpEvent::Plan(_))), "{events:?}");
    assert_eq!(events.last(), Some(&AcpEvent::Done(StopKind::EndTurn)));
    assert_eq!(agent.name(), "VSCodium Rust (ACP server)");
}

#[tokio::test]
async fn server_binary_serves_consecutive_prompts() {
    let dir = tempfile::tempdir().unwrap();
    let agent = AcpBackend::spawn(&spec("echo"), dir.path().into()).await.unwrap();
    for word in ["one", "two"] {
        let (tx, mut rx) = mpsc::unbounded_channel();
        run_turn(&agent, word.into(), tx).await;
        let mut texts = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            if let AcpEvent::Text(t) = ev {
                texts.push(t);
            }
        }
        assert_eq!(texts, vec![format!("echo: {word}")]);
    }
}
