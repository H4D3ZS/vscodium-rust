//! MCP tool bridge: serves the IDE's scope-guarded security tools to an
//! external ACP agent (Claude Code) that can only consume custom tools over
//! MCP. This is the transport-agnostic JSON-RPC dispatcher — a thin HTTP or
//! stdio transport wraps [`handle_request`]. Every `tools/call` runs through
//! the SAME engagement [`Guard`] the built-in agent uses, so an external agent
//! gains the native tools without escaping authorization.
//!
//! Exception to the project's "no new MCP servers" rule: the tools are already
//! native; this only exposes them to an external agent, and only through the
//! scope guard. See CLAUDE.md.

use super::super::security::scope::{probe_target, recon_target, Guard};
use serde_json::{json, Value};
use std::path::Path;

const PROTOCOL_VERSION: &str = "2024-11-05";

/// Schemas for the security tools exposed over the bridge. Recon first; more
/// are added here as each is confirmed safe to expose to an external agent.
fn tool_defs() -> Value {
    json!([
        {
            "name": "recon_subdomains",
            "description": "Passive subdomain enumeration via keyless OSINT (certificate transparency, passive DNS, web archive). Read-only. Scope-guarded to an authorized, approved engagement.",
            "inputSchema": {
                "type": "object",
                "required": ["domain"],
                "properties": { "domain": { "type": "string", "description": "Apex domain, e.g. example.com" } }
            }
        },
        {
            "name": "recon_probe",
            "description": "Active HTTP probe (httpx-style) of hosts, typically recon_subdomains output. Scope-guarded; out-of-scope hosts are skipped.",
            "inputSchema": {
                "type": "object",
                "required": ["targets"],
                "properties": { "targets": { "type": "array", "items": { "type": "string" }, "description": "Hosts or URLs to probe" } }
            }
        }
    ])
}

/// Handle one MCP JSON-RPC request. `guard` and `workspace` are the live scope
/// guard and engagement workspace, shared with the built-in agent. Returns
/// `None` for notifications (requests without an `id`), which get no response.
pub async fn handle_request(guard: &Guard, workspace: &Path, req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    id.as_ref()?; // notifications carry no id and get no reply
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "vscodium-rust-sec", "version": env!("CARGO_PKG_VERSION") }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_defs() })),
        "tools/call" => call_tool(guard, workspace, req.get("params")).await,
        other => Err(format!("method not found: {other}")),
    };
    Some(match result {
        Ok(value) => json!({ "jsonrpc": "2.0", "id": id, "result": value }),
        Err(message) => {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": message } })
        }
    })
}

/// Dispatch `tools/call`. A refusal by the scope guard (or bad arguments to a
/// known tool) is a tool result with `isError: true`, not a protocol error, so
/// the agent sees the reason and can adjust; an unknown tool is a protocol error.
async fn call_tool(
    guard: &Guard,
    workspace: &Path,
    params: Option<&Value>,
) -> Result<Value, String> {
    let params = params.ok_or("missing params")?;
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or("missing tool name")?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let outcome = match name {
        "recon_subdomains" => run_subdomains(guard, workspace, &args).await,
        "recon_probe" => run_probe(guard, workspace, &args).await,
        other => return Err(format!("unknown tool: {other}")),
    };
    Ok(match outcome {
        Ok(value) => json!({ "content": [{ "type": "text", "text": value.to_string() }] }),
        Err(denied) => {
            json!({ "content": [{ "type": "text", "text": denied }], "isError": true })
        }
    })
}

async fn run_subdomains(guard: &Guard, workspace: &Path, args: &Value) -> Result<Value, String> {
    let domain = args
        .get("domain")
        .and_then(Value::as_str)
        .ok_or("missing 'domain'")?;
    recon_target::authorize_enumeration(guard, workspace, "recon_subdomains", domain)?;
    let found = recon::enumerate(domain).await;
    serde_json::to_value(&found).map_err(|e| e.to_string())
}

async fn run_probe(guard: &Guard, workspace: &Path, args: &Value) -> Result<Value, String> {
    let targets: Vec<String> = args
        .get("targets")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if targets.is_empty() {
        return Err("missing 'targets' (array of hosts/URLs)".into());
    }
    let hosts = probe_target::authorize_probe(guard, workspace, "recon_probe", &targets)?;
    let results = recon::probe(hosts).await;
    serde_json::to_value(&results).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn initialize_and_tools_list() {
        let guard = Guard::default();
        let ws = std::env::temp_dir();
        let init = handle_request(
            &guard,
            &ws,
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize"}),
        )
        .await
        .unwrap();
        assert_eq!(init["result"]["protocolVersion"], PROTOCOL_VERSION);

        let list = handle_request(
            &guard,
            &ws,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        )
        .await
        .unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert!(tools.iter().any(|t| t["name"] == "recon_subdomains"));
        assert!(tools.iter().any(|t| t["name"] == "recon_probe"));
    }

    #[tokio::test]
    async fn a_notification_gets_no_response() {
        let guard = Guard::default();
        let ws = std::env::temp_dir();
        let reply = handle_request(
            &guard,
            &ws,
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        )
        .await;
        assert!(reply.is_none());
    }

    #[tokio::test]
    async fn tools_call_without_an_engagement_is_denied_before_any_network() {
        let guard = Guard::default();
        let ws = tempfile::tempdir().unwrap();
        let resp = handle_request(
            &guard,
            ws.path(),
            &json!({
                "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                "params": { "name": "recon_subdomains", "arguments": { "domain": "example.com" } }
            }),
        )
        .await
        .unwrap();
        assert_eq!(resp["result"]["isError"], json!(true));
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("not authorized"), "{text}");
    }

    #[tokio::test]
    async fn an_unknown_tool_is_a_protocol_error() {
        let guard = Guard::default();
        let ws = std::env::temp_dir();
        let resp = handle_request(
            &guard,
            &ws,
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"nope"}}),
        )
        .await
        .unwrap();
        assert!(resp["error"]["message"]
            .as_str()
            .unwrap()
            .contains("unknown tool"));
    }
}
