//! The built-in MCP server preset, how guarded servers are recognised, and
//! which of their tools stay visible to small local models.

use crate::mcp_registry::McpServerConfig;
use serde_json::{json, Value};

pub const SERVER_NAME: &str = "opencyber";
pub const CONTAINER: &str = "opencyber-beta";

/// Kept in the schema list even when local models get a trimmed tool set.
const CORE_AGENT_TOOLS: &[&str] = &[
    "oc_execute",
    "oc_http_request",
    "oc_catalog",
    "oc_engagement_create",
];

/// Disabled until the user enables it. Compact mode, plus upstream's own scope
/// enforcement as a second layer behind the local guard.
pub fn preset() -> McpServerConfig {
    let args = [
        "exec",
        "-i",
        "-e",
        "OPENCYBER_MCP_MODE=compact",
        "-e",
        "OPENCYBER_ENFORCE_SCOPE=1",
        CONTAINER,
        "opencyber-mcp",
    ];
    McpServerConfig::Stdio {
        command: "docker".into(),
        args: args.iter().map(|s| s.to_string()).collect(),
        env: Default::default(),
        cwd: None,
        enabled: false,
    }
}

/// Matches by name or launch command, so renaming the entry keeps it guarded.
pub fn is_opencyber_config(name: &str, config: &McpServerConfig) -> bool {
    let mentions = |s: &str| s.to_ascii_lowercase().contains("opencyber");
    mentions(name)
        || match config {
            McpServerConfig::Stdio { command, args, .. } => {
                mentions(command) || args.iter().any(|a| mentions(a))
            }
            McpServerConfig::Http { server_url, .. } => mentions(server_url),
        }
}

/// Catches a wrapper script whose config never mentions OpenCyber.
pub fn advertises_opencyber(tools: &[Value]) -> bool {
    tools
        .iter()
        .any(|t| matches!(t["name"].as_str(), Some("oc_catalog" | "oc_execute")))
}

fn tool_name(tool: &Value) -> Option<&str> {
    tool["function"]["name"]
        .as_str()
        .or_else(|| tool["name"].as_str())
}

/// Appends MCP tools in OpenAI function shape, skipping names already present.
pub fn merge_mcp_tools(tools: &mut Vec<Value>, mcp_tools: &[Value]) {
    for tool in mcp_tools {
        if !tools.iter().any(|t| tool_name(t) == tool_name(tool)) {
            tools.push(json!({ "type": "function", "function": tool }));
        }
    }
}

/// Puts the core OpenCyber tools first, where the local-model caps keep them.
pub fn promote_core_tools(tools: &mut Vec<Value>, mcp_tools: &[Value]) {
    let core: Vec<Value> = mcp_tools
        .iter()
        .filter(|t| tool_name(t).is_some_and(|n| CORE_AGENT_TOOLS.contains(&n)))
        .cloned()
        .collect();
    if core.is_empty() {
        return;
    }
    tools.retain(|t| !tool_name(t).is_some_and(|n| CORE_AGENT_TOOLS.contains(&n)));
    let rest = std::mem::take(tools);
    merge_mcp_tools(tools, &core);
    tools.extend(rest);
}
