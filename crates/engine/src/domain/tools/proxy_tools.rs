//! Agent tools for the native intercepting proxy (a Burp/Hetty alternative):
//! start/stop the local listener, list and replay captured flows, and manage
//! TLS interception. Plain HTTP is always captured; HTTPS is blind-tunnelled
//! unless MITM is enabled, and even then only authorized in-scope hosts are
//! decrypted (see [`crate::domain::security::mitm`]). Dispatched via
//! [`PROXY_TOOLS`] so the central router stays a single arm.

use super::registry::{AiTools, ToolDefinition};
use super::schemas::{obj_schema, td};
use crate::domain::security::{intercept_proxy, mitm};
use anyhow::Result;
use serde_json::{json, Value};

/// Agent tool names routed to [`AiTools::handle_proxy_tool`].
pub const PROXY_TOOLS: &[&str] = &[
    "proxy_start",
    "proxy_stop",
    "proxy_status",
    "proxy_flows",
    "proxy_replay",
    "proxy_ca",
    "proxy_clear",
];

impl AiTools {
    /// Dispatch a proxy tool by name (see [`PROXY_TOOLS`]).
    pub(crate) async fn handle_proxy_tool(&self, name: &str, args: Value) -> Result<Value> {
        match name {
            "proxy_start" => self.handle_proxy_start(args).await,
            "proxy_stop" => Ok(Self::proxy_stop_result()),
            "proxy_status" => Ok(Self::proxy_status_result()),
            "proxy_flows" => Ok(Self::proxy_flows_result(&args)),
            "proxy_replay" => self.handle_proxy_replay(args).await,
            "proxy_ca" => Ok(Self::proxy_ca_result()),
            "proxy_clear" => {
                intercept_proxy::clear_flows();
                Ok(json!({ "status": "success", "message": "flow buffer cleared" }))
            }
            other => {
                Ok(json!({ "status": "error", "error": format!("unknown proxy tool '{other}'") }))
            }
        }
    }

    /// Start the local intercepting proxy. `mitm: true` also enables TLS
    /// interception of in-scope hosts (returns the CA to install).
    async fn handle_proxy_start(&self, args: Value) -> Result<Value> {
        let port = args.get("port").and_then(Value::as_u64).unwrap_or(8080) as u16;
        let workspace = self.get_root_path();
        let bound = match intercept_proxy::start_proxy(port, workspace).await {
            Ok(p) => p,
            Err(message) => return Ok(json!({ "status": "error", "error": message })),
        };
        let want_mitm = args.get("mitm").and_then(Value::as_bool).unwrap_or(false);
        let mut out = json!({
            "status": "success",
            "listening": format!("http://127.0.0.1:{bound}"),
            "port": bound,
            "mitm": want_mitm,
            "hint": "Set your browser/tool HTTP+HTTPS proxy to 127.0.0.1 on this port.",
        });
        if want_mitm {
            mitm::set_enabled(true);
            if let (Value::Object(map), Ok((_, path))) = (&mut out, mitm::ca_cert_pem()) {
                map.insert("ca_cert_path".into(), json!(path));
                map.insert(
                    "mitm_note".into(),
                    json!(format!(
                        "Install + trust the CA at {path} to decrypt in-scope HTTPS. \
                         Out-of-scope hosts stay blind-tunnelled."
                    )),
                );
            }
        }
        Ok(out)
    }

    fn proxy_stop_result() -> Value {
        intercept_proxy::stop_proxy();
        mitm::set_enabled(false);
        json!({ "status": "success", "message": "proxy stopped" })
    }

    fn proxy_status_result() -> Value {
        let st = intercept_proxy::status();
        let mut out = serde_json::to_value(&st).unwrap_or_else(|_| json!({}));
        if let Value::Object(map) = &mut out {
            map.insert("status".into(), json!("success"));
            map.insert("mitm_enabled".into(), json!(mitm::is_enabled()));
        }
        out
    }

    fn proxy_flows_result(args: &Value) -> Value {
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(100) as usize;
        let flows = intercept_proxy::list_flows(limit);
        let count = flows.len();
        let flows_json = serde_json::to_value(&flows).unwrap_or_else(|_| json!([]));
        json!({ "status": "success", "count": count, "flows": flows_json })
    }

    async fn handle_proxy_replay(&self, args: Value) -> Result<Value> {
        let Some(id) = args.get("id").and_then(Value::as_u64) else {
            return Ok(json!({ "status": "error", "error": "missing 'id' (a flow id)" }));
        };
        match intercept_proxy::replay_flow(id).await {
            Ok(v) => Ok(json!({ "status": "success", "response": v })),
            Err(e) => Ok(json!({ "status": "error", "error": e })),
        }
    }

    fn proxy_ca_result() -> Value {
        match mitm::ca_cert_pem() {
            Ok((pem, path)) => json!({
                "status": "success",
                "ca_cert_path": path,
                "ca_cert_pem": pem,
                "install": "Import this certificate into your browser/OS trust store to \
                            decrypt in-scope HTTPS when MITM is enabled.",
            }),
            Err(e) => json!({ "status": "error", "error": e }),
        }
    }
}

/// Tool schemas, chained into the global tool set.
pub fn defs() -> Vec<ToolDefinition> {
    vec![
        td(
            "proxy_start",
            "Start the native intercepting proxy (Burp/Hetty-style) on a local port. Captures \
             plain-HTTP requests/responses in full and HTTPS connections as metadata. Set \
             'mitm': true to also decrypt HTTPS for authorized in-scope hosts (returns the local \
             CA to install); out-of-scope hosts are never decrypted. Point your browser's HTTP + \
             HTTPS proxy at 127.0.0.1 on the returned port.",
            obj_schema(
                &[],
                json!({
                    "port": { "type": "integer", "description": "Local port to bind (default 8080; 0 = OS-chosen)" },
                    "mitm": { "type": "boolean", "description": "Enable TLS interception of in-scope hosts (default false)" }
                }),
            ),
        ),
        td(
            "proxy_stop",
            "Stop the intercepting proxy and disable TLS interception. Captured flows are kept \
             until proxy_clear.",
            obj_schema(&[], json!({})),
        ),
        td(
            "proxy_status",
            "Report whether the proxy is running, its port, the captured-flow count and whether \
             TLS interception (MITM) is enabled.",
            obj_schema(&[], json!({})),
        ),
        td(
            "proxy_flows",
            "List captured flows (most recent first): method, URL, host, status, byte counts, \
             timing, and request/response body previews for intercepted (plaintext) flows.",
            obj_schema(
                &[],
                json!({ "limit": { "type": "integer", "description": "Max flows to return (default 100)" } }),
            ),
        ),
        td(
            "proxy_replay",
            "Replay a captured HTTP(S) flow by id through the upstream and return the fresh \
             response — the repeater primitive. Only intercepted (plaintext) flows can be \
             replayed; blind HTTPS tunnels cannot.",
            obj_schema(
                &["id"],
                json!({ "id": { "type": "integer", "description": "Flow id from proxy_flows" } }),
            ),
        ),
        td(
            "proxy_ca",
            "Return the local proxy CA certificate (PEM) and its on-disk path, to install/trust \
             so the MITM proxy can decrypt in-scope HTTPS. The CA private key never leaves this \
             machine.",
            obj_schema(&[], json!({})),
        ),
        td(
            "proxy_clear",
            "Clear the captured-flow ring buffer.",
            obj_schema(&[], json!({})),
        ),
    ]
}
