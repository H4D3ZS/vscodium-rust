//! ACP server: exposes an [`AgentBackend`] to other ACP editors over any
//! transport (stdio for the `vscodium-rust-acp` binary).

use super::backend::{AgentBackend, EventSink};
use super::convert_out::{event_update, permission_request, prompt_text, stop_reason};
use super::events::{AcpEvent, StopKind};
use agent_client_protocol::v1::schema as acp;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::{Agent, Client, ConnectTo};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc;

/// Serves `backend` until the peer disconnects.
pub async fn serve(backend: Arc<dyn AgentBackend>, transport: impl ConnectTo<Agent>) -> Result<(), agent_client_protocol::Error> {
    let (b_new, b_prompt, b_cancel) = (backend.clone(), backend.clone(), backend);
    let counter = Arc::new(AtomicU64::new(1));
    Agent
        .v1()
        .name("vscodium-rust-acp")
        .on_receive_request(
            async move |req: acp::InitializeRequest, responder, _cx| {
                let info = acp::Implementation::new("vscodium-rust-acp", env!("CARGO_PKG_VERSION"));
                responder.respond(
                    acp::InitializeResponse::new(req.protocol_version)
                        .agent_capabilities(acp::AgentCapabilities::new())
                        .agent_info(info),
                )
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: acp::NewSessionRequest, responder, _cx| {
                b_new.set_workspace(req.cwd.clone()).await;
                let id = format!("session-{}", counter.fetch_add(1, Ordering::Relaxed));
                responder.respond(acp::NewSessionResponse::new(id))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: acp::PromptRequest, responder, cx: ConnectionTo<Client>| {
                let backend = b_prompt.clone();
                let text = prompt_text(&req.prompt);
                cx.clone().spawn(async move {
                    let stop = run_prompt(&backend, &cx, &req.session_id, text).await;
                    responder.respond(acp::PromptResponse::new(stop_reason(&stop)))
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |_: acp::CancelNotification, _cx| {
                b_cancel.cancel().await;
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .connect_to(transport)
        .await
}

/// Runs one turn, relaying backend events to the client as `session/update`s
/// and permission prompts as `session/request_permission`.
async fn run_prompt(
    backend: &Arc<dyn AgentBackend>,
    cx: &ConnectionTo<Client>,
    session: &acp::SessionId,
    text: String,
) -> StopKind {
    let (sink, mut events): (EventSink, _) = mpsc::unbounded_channel();
    let turn = backend.prompt(text, sink);
    tokio::pin!(turn);
    let mut seen = HashSet::new();
    let result = loop {
        tokio::select! {
            r = &mut turn => break r,
            Some(ev) = events.recv() => relay(backend, cx, session, ev, &mut seen),
        }
    };
    while let Ok(ev) = events.try_recv() {
        relay(backend, cx, session, ev, &mut seen);
    }
    match result {
        Ok(kind) => kind,
        Err(e) => {
            let msg = acp::SessionUpdate::AgentMessageChunk(acp::ContentChunk::new(
                acp::ContentBlock::Text(acp::TextContent::new(format!("Error: {e}"))),
            ));
            let _ = cx.send_notification(acp::SessionNotification::new(session.clone(), msg));
            StopKind::Refused
        }
    }
}

fn relay(
    backend: &Arc<dyn AgentBackend>,
    cx: &ConnectionTo<Client>,
    session: &acp::SessionId,
    ev: AcpEvent,
    seen: &mut HashSet<String>,
) {
    if let AcpEvent::Permission(p) = &ev {
        // The backend blocks on the answer, so ask without stalling the relay.
        let pending = cx.send_request(permission_request(session, p)).block_task();
        let (id, backend) = (p.id, backend.clone());
        let _ = cx.spawn(async move {
            let choice = match pending.await.map(|r| r.outcome) {
                Ok(acp::RequestPermissionOutcome::Selected(s)) => Some(s.option_id.to_string()),
                _ => None,
            };
            backend.resolve_permission(id, choice);
            Ok(())
        });
        return;
    }
    if let Some(update) = event_update(&ev, seen) {
        let _ = cx.send_notification(acp::SessionNotification::new(session.clone(), update));
    }
}
