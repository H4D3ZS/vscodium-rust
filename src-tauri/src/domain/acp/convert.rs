//! Maps ACP schema types to [`AcpEvent`]s (and permission options back).

use super::events::{AcpEvent, PermissionOption, PermissionPrompt, PlanItem, StopKind, ToolInfo};
use agent_client_protocol::v1::schema as acp;

fn block_text(block: &acp::ContentBlock) -> Option<String> {
    match block {
        acp::ContentBlock::Text(t) => Some(t.text.clone()),
        _ => None,
    }
}

fn status_str(s: &acp::ToolCallStatus) -> &'static str {
    match s {
        acp::ToolCallStatus::Pending => "pending",
        acp::ToolCallStatus::InProgress => "in_progress",
        acp::ToolCallStatus::Completed => "completed",
        acp::ToolCallStatus::Failed => "failed",
        _ => "pending",
    }
}

/// Splits tool content into text output and diff events.
fn tool_content(content: &[acp::ToolCallContent]) -> (Option<String>, Vec<AcpEvent>) {
    let mut text = String::new();
    let mut diffs = Vec::new();
    for c in content {
        match c {
            acp::ToolCallContent::Content(c) => {
                if let Some(t) = block_text(&c.content) {
                    text.push_str(&t);
                }
            }
            acp::ToolCallContent::Diff(d) => diffs.push(AcpEvent::Diff {
                path: d.path.clone(),
                old: d.old_text.clone(),
                new: d.new_text.clone(),
            }),
            _ => {}
        }
    }
    ((!text.is_empty()).then_some(text), diffs)
}

fn plan_item(e: &acp::PlanEntry) -> PlanItem {
    let status = match e.status {
        acp::PlanEntryStatus::InProgress => "in_progress",
        acp::PlanEntryStatus::Completed => "completed",
        _ => "pending",
    };
    PlanItem { content: e.content.clone(), status: status.into() }
}

/// Converts one `session/update` payload into zero or more events.
pub fn update_events(update: &acp::SessionUpdate) -> Vec<AcpEvent> {
    match update {
        acp::SessionUpdate::AgentMessageChunk(c) => {
            block_text(&c.content).map(AcpEvent::Text).into_iter().collect()
        }
        acp::SessionUpdate::AgentThoughtChunk(c) => {
            block_text(&c.content).map(AcpEvent::Thought).into_iter().collect()
        }
        acp::SessionUpdate::ToolCall(tc) => {
            let (output, diffs) = tool_content(&tc.content);
            let info = ToolInfo {
                id: tc.tool_call_id.to_string(),
                title: tc.title.clone(),
                status: status_str(&tc.status).into(),
                output,
            };
            std::iter::once(AcpEvent::Tool(info)).chain(diffs).collect()
        }
        acp::SessionUpdate::ToolCallUpdate(u) => {
            let (output, diffs) = u.fields.content.as_deref().map_or((None, vec![]), tool_content);
            let info = ToolInfo {
                id: u.tool_call_id.to_string(),
                title: u.fields.title.clone().unwrap_or_default(),
                status: u.fields.status.as_ref().map_or("in_progress", status_str).into(),
                output,
            };
            std::iter::once(AcpEvent::Tool(info)).chain(diffs).collect()
        }
        acp::SessionUpdate::Plan(p) => vec![AcpEvent::Plan(p.entries.iter().map(plan_item).collect())],
        _ => Vec::new(),
    }
}

pub fn stop_kind(reason: &acp::StopReason) -> StopKind {
    match reason {
        acp::StopReason::MaxTokens => StopKind::MaxTokens,
        acp::StopReason::Refusal => StopKind::Refused,
        acp::StopReason::Cancelled => StopKind::Cancelled,
        _ => StopKind::EndTurn,
    }
}

pub fn permission_prompt(id: u64, req: &acp::RequestPermissionRequest) -> PermissionPrompt {
    let options = req
        .options
        .iter()
        .map(|o| PermissionOption {
            id: o.option_id.to_string(),
            name: o.name.clone(),
            allow: matches!(
                o.kind,
                acp::PermissionOptionKind::AllowOnce | acp::PermissionOptionKind::AllowAlways
            ),
        })
        .collect();
    let title = req.tool_call.fields.title.clone().unwrap_or_else(|| "Agent requests permission".into());
    PermissionPrompt { id, title, options }
}
