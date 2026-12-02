//! ACP client: hosts an external agent and drives `initialize` ->
//! `session/new` -> `session/prompt`, serving `fs/*`, `terminal/*` and
//! `session/request_permission` back to it.

use super::backend::{AgentBackend, EventSink};
use super::convert::stop_kind;
use super::events::StopKind;
use super::handlers::Shared;
use super::registry::{resolve_binary, AcpError, AgentSpec};
use agent_client_protocol::v1::schema as acp;
use agent_client_protocol::v1::{ConnectionTo, Responder};
use agent_client_protocol::Error as AcpErr;
use agent_client_protocol::{AcpAgent, AcpAgentConfig, Agent, Client, ConnectTo};
use async_trait::async_trait;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

struct PromptCmd {
    text: String,
    sink: EventSink,
    reply: oneshot::Sender<Result<StopKind, String>>,
}

/// Handle to one live agent session. Dropping it ends the connection and the
/// agent process.
pub struct AcpBackend {
    name: String,
    prompts: mpsc::UnboundedSender<PromptCmd>,
    cancel: mpsc::UnboundedSender<()>,
    shared: Arc<Shared>,
}

impl AcpBackend {
    /// Checks the binary exists, spawns the agent and completes the handshake.
    pub async fn spawn(spec: &AgentSpec, root: PathBuf) -> Result<Self, AcpError> {
        let binary = resolve_binary(spec)?;
        let config = AcpAgentConfig::new(binary)
            .args(spec.args.clone())
            .env("PATH", core_kit::runtime_env::augmented_path())
            .envs(spec.env.clone());
        Self::connect(spec.name.clone(), root, AcpAgent::new(config)).await
    }

    /// Connects over any transport (a process, or in-memory pipes in tests).
    pub async fn connect(
        name: String,
        root: PathBuf,
        transport: impl ConnectTo<Client>,
    ) -> Result<Self, AcpError> {
        let root = root.canonicalize().map_err(|e| AcpError::Config(format!("workspace root: {e}")))?;
        let shared = Arc::new(Shared::new(root));
        let (prompts, prompt_rx) = mpsc::unbounded_channel();
        let (cancel, cancel_rx) = mpsc::unbounded_channel();
        let (ready_tx, ready_rx) = oneshot::channel();

        let task_shared = shared.clone();
        tokio::spawn(async move {
            let result = run(transport, task_shared, prompt_rx, cancel_rx, ready_tx).await;
            if let Err(e) = result {
                tracing::warn!("ACP connection ended: {e}");
            }
        });

        match ready_rx.await {
            Ok(Ok(())) => Ok(Self { name, prompts, cancel, shared }),
            Ok(Err(e)) => Err(AcpError::Protocol(e)),
            Err(_) => Err(AcpError::Protocol("agent exited during startup".into())),
        }
    }

}

#[async_trait]
impl AgentBackend for AcpBackend {
    fn name(&self) -> String {
        self.name.clone()
    }

    async fn prompt(&self, text: String, sink: EventSink) -> Result<StopKind, String> {
        let (reply, rx) = oneshot::channel();
        self.prompts
            .send(PromptCmd { text, sink, reply })
            .map_err(|_| "agent connection is closed".to_string())?;
        rx.await.map_err(|_| "agent connection closed mid-turn".to_string())?
    }

    fn resolve_permission(&self, id: u64, option: Option<String>) {
        self.shared.resolve_permission(id, option);
    }

    async fn cancel(&self) {
        let _ = self.cancel.send(());
        self.shared.cancel_permissions();
    }
}

async fn run(
    transport: impl ConnectTo<Client>,
    shared: Arc<Shared>,
    prompts: mpsc::UnboundedReceiver<PromptCmd>,
    cancel: mpsc::UnboundedReceiver<()>,
    ready: oneshot::Sender<Result<(), String>>,
) -> Result<(), AcpErr> {
    let root = shared.root.clone();
    let loop_shared = shared.clone();
    let shared_perm = shared.clone();
    let (s1, s2, s3, s4, s5, s6, s7, s8) = (
        shared.clone(), shared.clone(), shared.clone(), shared.clone(),
        shared.clone(), shared.clone(), shared.clone(), shared.clone(),
    );
    let builder = Client
        .v1()
        .name("vscodium-rust")
        .on_receive_notification(
            async move |n: acp::SessionNotification, _cx| {
                s1.forward_update(&n.update);
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |req: acp::ReadTextFileRequest, responder, _cx| {
                respond(responder, s2.read_file(&req))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: acp::WriteTextFileRequest, responder, cx: ConnectionTo<Agent>| {
                let shared = s3.clone();
                cx.spawn(async move { respond(responder, shared.write_file(&req).await) })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: acp::CreateTerminalRequest, responder, cx: ConnectionTo<Agent>| {
                let shared = s4.clone();
                cx.spawn(async move { respond(responder, shared.create_terminal(&req).await) })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: acp::TerminalOutputRequest, responder, _cx| {
                respond(responder, s5.terminal_output(&req))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: acp::WaitForTerminalExitRequest, responder, cx: ConnectionTo<Agent>| {
                let shared = s6.clone();
                cx.spawn(async move { respond(responder, shared.wait_terminal(&req).await) })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: acp::KillTerminalRequest, responder, _cx| {
                let r = s7.terminals.kill(&req.terminal_id.to_string());
                respond(responder, r.map(|_| acp::KillTerminalResponse::new()))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: acp::ReleaseTerminalRequest, responder, _cx| {
                let r = s8.terminals.release(&req.terminal_id.to_string());
                respond(responder, r.map(|_| acp::ReleaseTerminalResponse::new()))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |req: acp::RequestPermissionRequest, responder, cx: ConnectionTo<Agent>| {
                let rx = shared_perm.begin_permission(&req);
                cx.spawn(async move { respond_permission(responder, rx.await.ok().flatten()) })
            },
            agent_client_protocol::on_receive_request!(),
        );
    let mut ready = Some(ready);
    let outcome = builder
        .connect_with(transport, async move |cx: ConnectionTo<Agent>| {
            let session = match handshake(&cx, root).await {
                Ok(id) => id,
                Err(e) => {
                    if let Some(r) = ready.take() {
                        let _ = r.send(Err(e.to_string()));
                    }
                    return Err(e);
                }
            };
            if let Some(r) = ready.take() {
                let _ = r.send(Ok(()));
            }
            turn_loop(&cx, &loop_shared, session, prompts, cancel).await
        })
        .await;
    shared.cancel_permissions();
    outcome
}

async fn handshake(cx: &ConnectionTo<Agent>, root: PathBuf) -> Result<acp::SessionId, AcpErr> {
    let caps = acp::ClientCapabilities::new()
        .fs(acp::FileSystemCapabilities::new().read_text_file(true).write_text_file(true))
        .terminal(true);
    let init = acp::InitializeRequest::new(agent_client_protocol::schema::ProtocolVersion::V1)
        .client_capabilities(caps)
        .client_info(acp::Implementation::new("vscodium-rust", env!("CARGO_PKG_VERSION")));
    cx.send_request(init).block_task().await?;
    let session = cx.send_request(acp::NewSessionRequest::new(root)).block_task().await?;
    Ok(session.session_id)
}

/// Serves prompts one at a time; `cancel` interrupts the in-flight one.
async fn turn_loop(
    cx: &ConnectionTo<Agent>,
    shared: &Shared,
    session: acp::SessionId,
    mut prompts: mpsc::UnboundedReceiver<PromptCmd>,
    mut cancel: mpsc::UnboundedReceiver<()>,
) -> Result<(), AcpErr> {
    while let Some(cmd) = prompts.recv().await {
        while cancel.try_recv().is_ok() {}
        if let Ok(mut s) = shared.sink.lock() {
            *s = Some(cmd.sink);
        }
        let block = acp::ContentBlock::Text(acp::TextContent::new(cmd.text));
        let mut fut = Box::pin(cx.send_request(acp::PromptRequest::new(session.clone(), vec![block])).block_task());
        let result = loop {
            tokio::select! {
                r = &mut fut => break r,
                Some(()) = cancel.recv() => {
                    let _ = cx.send_notification(acp::CancelNotification::new(session.clone()));
                }
            }
        };
        if let Ok(mut s) = shared.sink.lock() {
            *s = None;
        }
        let _ = cmd.reply.send(result.map(|r| stop_kind(&r.stop_reason)).map_err(|e| e.to_string()));
    }
    Ok(())
}

fn respond<T: agent_client_protocol::JsonRpcResponse>(
    responder: Responder<T>,
    result: Result<T, String>,
) -> Result<(), AcpErr> {
    match result {
        Ok(v) => responder.respond(v),
        Err(e) => responder.respond_with_internal_error(e),
    }
}

fn respond_permission(
    responder: Responder<acp::RequestPermissionResponse>,
    choice: Option<String>,
) -> Result<(), AcpErr> {
    let outcome = match choice {
        Some(id) => acp::RequestPermissionOutcome::Selected(acp::SelectedPermissionOutcome::new(id)),
        None => acp::RequestPermissionOutcome::Cancelled,
    };
    responder.respond(acp::RequestPermissionResponse::new(outcome))
}
