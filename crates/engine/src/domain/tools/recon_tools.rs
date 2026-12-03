//! Native passive subdomain enumeration (`recon_subdomains`), backed by the
//! `recon` crate. Scope-guarded: the apex must lie in an authorized,
//! operator-approved engagement, and enumeration is Passive tier — read-only
//! OSINT against public sources, with no packets sent to the target itself.

use super::registry::{AiTools, ToolDefinition};
use super::schemas::{obj_schema, str_prop, td};
use crate::domain::security::scope::recon_target;
use anyhow::Result;
use serde_json::{json, Value};

impl AiTools {
    /// Passive subdomain enumeration across keyless OSINT sources (certificate
    /// transparency, passive DNS, web archive). Authorized, in-scope apex only.
    pub(crate) async fn handle_recon_subdomains(&self, args: Value) -> Result<Value> {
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
}

/// Tool schema for `recon_subdomains`, chained into the global tool set.
pub fn defs() -> Vec<ToolDefinition> {
    vec![td(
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
    )]
}
