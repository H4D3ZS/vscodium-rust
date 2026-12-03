//! Live offensive-security agent tools, extracted from `security_tools.rs` and
//! `dispatch.rs` so each stays small and — where it touches the network — scope-
//! guarded, without pushing those at-ceiling files over their size limit. Targets
//! that reach the network are authorized against the engagement scope before any
//! I/O; the dispatch arms are unchanged (these are still methods on `AiTools`).

use super::registry::AiTools;
use crate::domain::security::scope::{probe_target, scan_target, web_target};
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

    /// Port scan of one in-scope host (native naabu, async connect-scan). Active
    /// tier, scope-guarded — the host must be inside an authorized engagement; it
    /// previously scanned any target with no authorization at all. `ports` may be
    /// a JSON array of numbers or a string like "80,443,8000-8100"; when absent,
    /// naabu's top-ports list is used.
    pub(crate) async fn network_port_scanner(&self, args: Value) -> Result<Value> {
        let target = args["target"]
            .as_str()
            .ok_or_else(|| anyhow!("Missing target"))?;
        if let Err(message) = probe_target::authorize_probe(
            &self.mcp_registry.guard,
            &self.get_root_path(),
            "network_port_scanner",
            &[target.to_string()],
        ) {
            return Ok(json!({ "status": "denied", "message": message }));
        }
        let ports: Vec<u16> = match &args["ports"] {
            Value::Array(arr) => arr
                .iter()
                .filter_map(|v| v.as_u64().map(|n| n as u16))
                .collect(),
            Value::String(s) => naabu::parse_ports(s),
            _ => naabu::top_ports(),
        };
        let open_ports = naabu::scan(target, &ports, 200, 800).await;
        Ok(json!({ "target": target, "open_ports": open_ports }))
    }

    /// Agent tool: scan JS bundles/chunks for leaked secrets (url or local path).
    /// The URL branch fetches the target, so it is scope-guarded (Active); the
    /// local-path branch reads an already-validated workspace path (no network).
    pub(crate) async fn chunk_secret_scan(&self, args: Value) -> Result<Value> {
        if let Some(url) = args.get("url").and_then(|v| v.as_str()) {
            if let Err(message) = web_target::authorize_url(
                &self.mcp_registry.guard,
                &self.get_root_path(),
                "chunk_secret_scan",
                url,
            ) {
                return Ok(json!({ "status": "denied", "message": message }));
            }
            let summary = crate::chunk_secrets::scan_url(url, Self::security_http_client())
                .await
                .map_err(|e| anyhow!(e))?;
            return serde_json::to_value(summary).map_err(|e| anyhow!(e));
        }
        let path_str = args
            .get("path")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Provide either 'url' or 'path'"))?;
        let root = self.root_path.lock().await.clone();
        let full_path = self.validate_path(&root, path_str)?;
        let cap = args
            .get("max_files")
            .and_then(|v| v.as_u64())
            .unwrap_or(2_000) as usize;
        let summary =
            crate::chunk_secrets::scan_directory(&full_path, cap).map_err(|e| anyhow!(e))?;
        serde_json::to_value(summary).map_err(|e| anyhow!(e))
    }

    /// Agent tool: combined bounty recon (chunk secrets + XSS probe) on a URL.
    /// Scope-guarded at the Intrusive tier — it fetches the target and, by
    /// default, injects XSS probes, so the host must be in an authorized
    /// engagement (it previously ran against any URL with no authorization).
    pub(crate) async fn bounty_scan(&self, args: Value) -> Result<Value> {
        let url = args["url"].as_str().ok_or_else(|| anyhow!("Missing url"))?;
        if let Err(message) = scan_target::authorize_scan(
            &self.mcp_registry.guard,
            &self.get_root_path(),
            "bounty_scan",
            url,
        ) {
            return Ok(json!({ "status": "denied", "message": message }));
        }
        let include_xss = args
            .get("include_xss")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let summary =
            crate::security_native::bounty_scan_url(url, Self::security_http_client(), include_xss)
                .await
                .map_err(|e| anyhow!(e))?;
        serde_json::to_value(summary).map_err(|e| anyhow!(e))
    }

    /// Agent tool: live network scan (nmap-style) of one host. Scope-guarded at
    /// the Active tier — the target host must be inside an authorized engagement
    /// (it previously built and ran the scan command against any target).
    pub(crate) async fn handle_network_scan(&self, args: Value) -> Result<Value> {
        let target = args["target"].as_str().unwrap_or("").trim();
        if target.is_empty() {
            return Err(anyhow!("Missing target"));
        }
        if let Err(message) = probe_target::authorize_probe(
            &self.mcp_registry.guard,
            &self.get_root_path(),
            "network_scan",
            &[target.to_string()],
        ) {
            return Ok(json!({ "status": "denied", "message": message }));
        }
        let intensity = args["intensity"].as_str().unwrap_or("normal");
        let cmd = crate::pentest_executor::build_network_scan_command(target, intensity);
        let result = self.run_command(json!({ "command": cmd })).await?;
        Ok(json!({
            "execution_mode": "live",
            "tool": "network_scan",
            "target": target,
            "command": cmd,
            "result": result,
        }))
    }

    /// Agent tool: look up public exploits for a query (searchsploit-style, local
    /// DB). No network target, so no scope gate — it only queries a local corpus.
    pub(crate) async fn handle_exploit_lookup(&self, args: Value) -> Result<Value> {
        let query = args["query"].as_str().unwrap_or("").trim();
        if query.is_empty() {
            return Err(anyhow!("Missing query"));
        }
        let cmd = crate::pentest_executor::build_exploit_lookup_command(query);
        let result = self.run_command(json!({ "command": cmd })).await?;
        Ok(json!({
            "execution_mode": "live",
            "tool": "exploit_lookup",
            "query": query,
            "command": cmd,
            "result": result,
        }))
    }
}
