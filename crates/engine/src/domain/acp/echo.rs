//! Deterministic backend with no model behind it. It replays a canned turn
//! (thought, tool call, plan, echoed text), which makes the ACP server testable
//! without an inference server. Select it with `VSCODIUM_ACP_BACKEND=echo`.

use super::backend::{AgentBackend, EventSink};
use super::events::{AcpEvent, PlanItem, StopKind, ToolInfo};
use async_trait::async_trait;

#[derive(Default)]
pub struct EchoBackend;

#[async_trait]
impl AgentBackend for EchoBackend {
    fn name(&self) -> String {
        "Echo (test)".into()
    }

    async fn prompt(&self, text: String, sink: EventSink) -> Result<StopKind, String> {
        let tool = |status: &str| ToolInfo {
            id: "echo-1".into(),
            title: "echo".into(),
            status: status.into(),
            output: (status == "completed").then(|| text.clone()),
        };
        let plan = |status: &str| vec![PlanItem { content: "Echo the prompt".into(), status: status.into() }];
        let events = [
            AcpEvent::Thought("thinking".into()),
            AcpEvent::Plan(plan("in_progress")),
            AcpEvent::Tool(tool("in_progress")),
            AcpEvent::Tool(tool("completed")),
            AcpEvent::Text(format!("echo: {text}")),
            AcpEvent::Plan(plan("completed")),
        ];
        for ev in events {
            sink.send(ev).map_err(|_| "client went away".to_string())?;
        }
        Ok(StopKind::EndTurn)
    }

    async fn cancel(&self) {}
}
