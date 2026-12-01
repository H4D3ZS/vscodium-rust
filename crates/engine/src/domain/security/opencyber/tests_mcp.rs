//! End to end over real stdio against a fake MCP server (needs `python3`):
//! handshake, tools/list, tools/call, and the guard inside the registry.

use super::tests_guard::{toml_for, write_engagement, ID};
use crate::mcp_registry::McpRegistry;
use serde_json::json;

/// Like the official SDK, rejects requests made before the handshake. It floods
/// stderr to prove the client drains it.
const FAKE_SERVER: &str = r#"
import json, sys
ready = False
sys.stderr.write("noise\n" * 40000); sys.stderr.flush()
for line in sys.stdin:
    msg = json.loads(line)
    method, mid = msg.get("method"), msg.get("id")
    if method == "notifications/initialized":
        ready = True
        continue
    if mid is None:
        continue
    if method == "initialize":
        out = {"result": {"protocolVersion": "2025-06-18", "capabilities": {}}}
    elif not ready:
        out = {"error": {"code": -32002, "message": "not initialized"}}
    elif method == "tools/list":
        schema = {"type": "object", "properties": {"url": {"type": "string"}}}
        names = ["oc_catalog", "oc_http_request"]
        out = {"result": {"tools": [{"name": n, "inputSchema": schema} for n in names]}}
    elif method == "tools/call":
        echo = {"ok": True, "received": msg["params"]["arguments"]}
        out = {"result": {"structuredContent": echo, "content": [], "isError": False}}
    else:
        out = {"error": {"code": -32601, "message": "Method not found"}}
    print(json.dumps(dict(out, jsonrpc="2.0", id=mid)), flush=True)
"#;

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn native_registry_calls_a_real_stdio_server_through_the_guard() {
    let ws = tempfile::tempdir().unwrap();
    let script = ws.path().join("fake_mcp.py");
    std::fs::write(&script, FAKE_SERVER).unwrap();
    let config = ws.path().join("mcp_servers.json");
    // Deliberately not named "opencyber": the advertised tools must trigger the guard.
    let servers = json!({ "mcpServers": { "wrapper": {
        "command": "python3", "args": ["-I", script.to_str().unwrap()] } } });
    std::fs::write(&config, servers.to_string()).unwrap();
    let registry = McpRegistry::new(config);

    // Connect on one runtime and drop it, as the native shell does.
    runtime().block_on(registry.initialize_servers()).unwrap();

    runtime().block_on(async {
        let tools = registry.list_tools().await.unwrap();
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0]["parameters"]["type"], "object");

        let args = json!({ "method": "GET", "url": "https://api.example.com/" });
        let call = |args| registry.call_tool("oc_http_request", args, Some(ws.path()));
        let refused = call(args.clone()).await.unwrap_err().to_string();
        assert!(refused.contains("no engagement file"), "{refused}");

        let digest = write_engagement(ws.path(), &toml_for(ID, true));
        registry.guard.approve(ws.path(), &digest).unwrap();
        let reply = call(args).await.unwrap();
        let received = &reply["structuredContent"]["received"];
        assert_eq!(received["engagement_id"], ID);
        assert_eq!(received["follow_redirects"], false);

        let outside = json!({ "method": "GET", "url": "https://evil.net/" });
        assert!(call(outside)
            .await
            .unwrap_err()
            .to_string()
            .contains("evil.net"));

        let missing = registry.call_tool("nope", json!({}), Some(ws.path())).await;
        assert!(missing
            .unwrap_err()
            .to_string()
            .starts_with("Tool not found"));
    });
}

#[test]
fn a_server_that_exits_fails_fast_with_its_stderr() {
    let started = std::time::Instant::now();
    let args = vec!["-c", "echo 'No such container: opencyber-beta' >&2; exit 1"];
    let result = runtime().block_on(crate::mcp_client::McpClient::spawn_with_env("sh", args, &Default::default(), None));
    let error = format!("{:#}", result.err().expect("handshake must fail"));
    assert!(error.contains("No such container"), "{error}");
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}
