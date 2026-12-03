//! Live web-offense agent tools, extracted from `security_tools.rs` so each can
//! be scope-guarded without pushing that (at-ceiling) file over its size limit.
//! Every target is authorized against the engagement scope before any network
//! I/O — the dispatch arms are unchanged (these are still methods on `AiTools`).

use super::registry::AiTools;
use crate::domain::security::scope::scan_target;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};

impl AiTools {
    /// Agent tool: native Vega DAST scan of a live URL (Intrusive: crawl + inject).
    /// Scope-guarded — it previously ran with a hardcoded `authorized: true`, so an
    /// agent could point it at any host; now the target must be in the engagement.
    pub(crate) async fn vega_dast_scan(&self, args: Value) -> Result<Value> {
        let url = args["url"].as_str().ok_or_else(|| anyhow!("Missing url"))?;
        if let Err(message) = scan_target::authorize_scan(
            &self.mcp_registry.guard,
            &self.get_root_path(),
            "vega_dast_scan",
            url,
        ) {
            return Ok(json!({ "status": "denied", "message": message }));
        }
        let opts = crate::vega::VegaScanOptions {
            target_url: url.to_string(),
            authorized: true,
            max_pages: args
                .get("max_pages")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize),
            max_depth: args
                .get("max_depth")
                .and_then(|v| v.as_u64())
                .map(|n| n as u32),
            injection_modules: None,
            run_passive: Some(true),
            ai_triage: args.get("ai_triage").and_then(|v| v.as_bool()),
            ai_model: None,
            inference_url: None,
            session_cookie: args
                .get("session_cookie")
                .and_then(|v| v.as_str())
                .map(String::from),
        };
        let result = crate::vega::run_campaign(opts)
            .await
            .map_err(|e| anyhow!(e))?;
        serde_json::to_value(result).map_err(|e| anyhow!(e))
    }
}
