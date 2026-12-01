//! Server direction: maps backend events to ACP schema types, and prompt
//! content back to plain text.

use super::events::{AcpEvent, PermissionPrompt, PlanItem, StopKind};
use agent_client_protocol::v1::schema as acp;
use std::collections::HashSet;

fn text_block(s: String) -> acp::ContentBlock {
    acp::ContentBlock::Text(acp::TextContent::new(s))
}

fn chunk(s: String) -> acp::ContentChunk {
    acp::ContentChunk::new(text_block(s))
}

fn tool_status(s: &str) -> acp::ToolCallStatus {
    match s {
        "in_progress" => acp::ToolCallStatus::InProgress,
        "completed" => acp::ToolCallStatus::Completed,
        "failed" => acp::ToolCallStatus::Failed,
        _ => acp::ToolCallStatus::Pending,
    }
}

fn plan_entry(p: &PlanItem) -> acp::PlanEntry {
    let status = match p.status.as_str() {
        "in_progress" => acp::PlanEntryStatus::InProgress,
        "completed" => acp::PlanEntryStatus::Completed,
        _ => acp::PlanEntryStatus::Pending,
    };
    acp::PlanEntry::new(p.content.clone(), acp::PlanEntryPriority::Medium, status)
}

/// Maps a backend event to a `session/update` payload. `seen` tracks tool ids
/// already announced, so repeats become `tool_call_update`s.
pub fn event_update(ev: &AcpEvent, seen: &mut HashSet<String>) -> Option<acp::SessionUpdate> {
    Some(match ev {
        AcpEvent::Text(t) => acp::SessionUpdate::AgentMessageChunk(chunk(t.clone())),
        AcpEvent::Notice(t) => acp::SessionUpdate::AgentMessageChunk(chunk(format!("\n_{t}_\n"))),
        AcpEvent::Thought(t) => acp::SessionUpdate::AgentThoughtChunk(chunk(t.clone())),
        AcpEvent::Plan(items) => acp::SessionUpdate::Plan(acp::Plan::new(items.iter().map(plan_entry).collect())),
        AcpEvent::Tool(t) => {
            let content: Vec<acp::ToolCallContent> =
                t.output.iter().map(|o| acp::ToolCallContent::from(text_block(o.clone()))).collect();
            if seen.insert(t.id.clone()) {
                let call = acp::ToolCall::new(t.id.clone(), t.title.clone());
                acp::SessionUpdate::ToolCall(call.status(tool_status(&t.status)).content(content))
            } else {
                let fields = acp::ToolCallUpdateFields::new().status(tool_status(&t.status)).content(content);
                acp::SessionUpdate::ToolCallUpdate(acp::ToolCallUpdate::new(t.id.clone(), fields))
            }
        }
        _ => return None,
    })
}

pub fn stop_reason(kind: &StopKind) -> acp::StopReason {
    match kind {
        StopKind::EndTurn => acp::StopReason::EndTurn,
        StopKind::MaxTokens => acp::StopReason::MaxTokens,
        StopKind::Refused => acp::StopReason::Refusal,
        StopKind::Cancelled => acp::StopReason::Cancelled,
    }
}

/// Builds the `session/request_permission` request for a backend prompt.
pub fn permission_request(session: &acp::SessionId, p: &PermissionPrompt) -> acp::RequestPermissionRequest {
    let options = p
        .options
        .iter()
        .map(|o| {
            let kind = if o.allow {
                acp::PermissionOptionKind::AllowOnce
            } else {
                acp::PermissionOptionKind::RejectOnce
            };
            acp::PermissionOption::new(o.id.clone(), o.name.clone(), kind)
        })
        .collect();
    let fields = acp::ToolCallUpdateFields::new().title(p.title.clone());
    let call = acp::ToolCallUpdate::new(format!("perm-{}", p.id), fields);
    acp::RequestPermissionRequest::new(session.clone(), call, options)
}

/// Flattens prompt content blocks into plain text for a text-only backend.
pub fn prompt_text(blocks: &[acp::ContentBlock]) -> String {
    let parts: Vec<String> = blocks
        .iter()
        .filter_map(|b| match b {
            acp::ContentBlock::Text(t) => Some(t.text.clone()),
            acp::ContentBlock::ResourceLink(l) => Some(format!("@{}", l.uri)),
            acp::ContentBlock::Resource(r) => match &r.resource {
                acp::EmbeddedResourceResource::TextResourceContents(t) => Some(format!("[{}]\n{}", t.uri, t.text)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    parts.join("\n")
}
