//! Native recon tools, backed by the `recon` crate: passive subdomain
//! enumeration (`recon_subdomains`, Passive tier) and active HTTP probing
//! (`recon_probe`, Active tier). Every call is scope-guarded to an authorized,
//! operator-approved engagement before any network I/O, and dispatched here via
//! [`RECON_TOOLS`] so the central router stays a single arm.

use super::registry::{AiTools, ToolDefinition};
use super::schemas::{obj_schema, str_prop, td};
use crate::domain::security::scope::{probe_target, recon_target};
use anyhow::Result;
use serde_json::{json, Value};

/// Soft cap on hosts probed in one `recon_probe` call (bounds work + memory).
const MAX_PROBE_TARGETS: usize = 2000;

/// Agent tool names routed to [`AiTools::handle_recon_tool`].
pub const RECON_TOOLS: &[&str] = &["recon_subdomains", "recon_probe"];

impl AiTools {
    /// Dispatch a recon tool by name (see [`RECON_TOOLS`]).
    pub(crate) async fn handle_recon_tool(&self, name: &str, args: Value) -> Result<Value> {
        match name {
            "recon_subdomains" => self.handle_recon_subdomains(args).await,
            "recon_probe" => self.handle_recon_probe(args).await,
            other => {
                Ok(json!({ "status": "error", "error": format!("unknown recon tool '{other}'") }))
            }
        }
    }

    /// Passive subdomain enumeration across keyless OSINT sources. Passive tier,
    /// authorized in-scope apex only.
    async fn handle_recon_subdomains(&self, args: Value) -> Result<Value> {
        let Some(domain) = args.get("domain").and_then(Value::as_str) else {
            return Ok(
                json!({ "status": "error", "error": "missing 'domain' (an apex like example.com)" }),
            );
        };
        let workspace = self.get_root_path();
        let guard = &self.mcp_registry.guard;
        if let Err(message) =
            recon_target::authorize_enumeration(guard, &workspace, "recon_subdomains", domain)
        {
            return Ok(json!({ "status": "denied", "message": message }));
        }
        let found = recon::enumerate(domain).await;
        let count = found.subdomains.len();
        let mut out = serde_json::to_value(&found).unwrap_or_else(|_| json!({}));
        if let Value::Object(map) = &mut out {
            map.insert("status".into(), json!("success"));
            map.insert("count".into(), json!(count));
        }
        Ok(out)
    }

    /// Active HTTP probing (httpx-style) of in-scope hosts. Active tier; only the
    /// hosts the engagement authorizes are probed, the rest are skipped.
    async fn handle_recon_probe(&self, args: Value) -> Result<Value> {
        let targets = collect_targets(&args);
        if targets.is_empty() {
            return Ok(json!({
                "status": "error",
                "error": "missing 'targets' (array of hosts/URLs) or 'target'"
            }));
        }
        let workspace = self.get_root_path();
        let guard = &self.mcp_registry.guard;
        let mut authorized =
            match probe_target::authorize_probe(guard, &workspace, "recon_probe", &targets) {
                Ok(hosts) => hosts,
                Err(message) => return Ok(json!({ "status": "denied", "message": message })),
            };
        let truncated = authorized.len() > MAX_PROBE_TARGETS;
        authorized.truncate(MAX_PROBE_TARGETS);
        let results = recon::probe(authorized).await;
        let alive = results.iter().filter(|p| p.alive).count();
        let results_json = serde_json::to_value(&results).unwrap_or_else(|_| json!([]));
        Ok(json!({
            "status": "success",
            "requested": targets.len(),
            "probed": results.len(),
            "alive": alive,
            "truncated": truncated,
            "results": results_json,
        }))
    }
}

/// Pull probe targets from either `targets: [..]` or a single `target`.
fn collect_targets(args: &Value) -> Vec<String> {
    if let Some(arr) = args.get("targets").and_then(Value::as_array) {
        return arr
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
    }
    args.get("target")
        .and_then(Value::as_str)
        .map(|s| vec![s.to_string()])
        .unwrap_or_default()
}

/// Tool schemas, chained into the global tool set.
pub fn defs() -> Vec<ToolDefinition> {
    vec![
        td(
            "recon_subdomains",
            "Passive subdomain enumeration for an apex domain via keyless OSINT sources \
             (certificate transparency crt.sh + CertSpotter, passive DNS AlienVault OTX + Anubis, \
             HackerTarget, Internet Archive). Read-only — no packets are sent to the target. \
             Scope-guarded: the domain must be covered by an authorized, approved engagement \
             (in_scope listing example.com or *.example.com).",
            obj_schema(
                &["domain"],
                json!({ "domain": str_prop("Apex domain to enumerate, e.g. example.com") }),
            ),
        ),
        td(
            "recon_probe",
            "Active HTTP probe (httpx-style) of one or more hosts — typically the output of \
             recon_subdomains. Tries https then http, follows redirects, and reports status, \
             final URL, page title and server/content-type. Scope-guarded at the active tier: \
             only hosts inside the approved engagement are probed; out-of-scope hosts are skipped.",
            obj_schema(
                &["targets"],
                json!({
                    "targets": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Hosts or URLs to probe (e.g. the subdomains from recon_subdomains)"
                    }
                }),
            ),
        ),
    ]
}
