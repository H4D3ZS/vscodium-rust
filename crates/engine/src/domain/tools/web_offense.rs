//! Offensive web-target tools: HTTP intruder (parameterized fuzzing), HTTP
//! repeater (manual request workbench) and the live-URL APEX red-team scan.
//! All scope-guarded to an authorized, operator-approved engagement.
use super::registry::{AiTools, ToolDefinition};
use super::schemas::{obj_schema, str_prop, td};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};

impl AiTools {
    /// Parameterized brute-force / fuzzing (Burp-Intruder style). Scope-guarded:
    /// the target host must be in an authorized, operator-approved engagement, and
    /// the call is destructive-manual so the operator approves each exact run.
    pub(crate) async fn handle_http_intruder(&self, args: Value) -> Result<Value> {
        let url = args
            .get("url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing url (use § to mark the injection point)"))?
            .to_string();
        let workspace = self.get_root_path();
        let guard = &self.mcp_registry.guard;
        crate::domain::security::scope::web_target::authorize_url(
            guard,
            &workspace,
            "http_intruder",
            &url,
        )
        .map_err(|e| anyhow!(e))?;

        let payloads: Vec<String> = args
            .get("payloads")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        if payloads.is_empty() {
            return Err(anyhow!("`payloads` must be a non-empty array of strings"));
        }
        let headers: Vec<(String, String)> = args
            .get("headers")
            .and_then(|v| v.as_object())
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let req = crate::intruder::IntruderRequest {
            method: args
                .get("method")
                .and_then(|v| v.as_str())
                .unwrap_or("GET")
                .to_string(),
            url,
            headers,
            body: args
                .get("body")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            payloads,
            grep: args.get("grep").and_then(|v| v.as_str()).map(String::from),
            follow_redirects: args
                .get("follow_redirects")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            concurrency: args
                .get("concurrency")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize),
        };
        let result = crate::intruder::run(req).await.map_err(|e| anyhow!(e))?;
        Ok(json!(result))
    }

    /// Raw HTTP request workbench — send one crafted request, get the full
    /// response. Scope-guarded (Active tier): the target host must be in an
    /// authorized, operator-approved engagement.
    pub(crate) async fn handle_http_repeater(&self, args: Value) -> Result<Value> {
        let url = args
            .get("url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing url"))?
            .to_string();
        let workspace = self.get_root_path();
        let guard = &self.mcp_registry.guard;
        crate::domain::security::scope::web_target::authorize_url(
            guard,
            &workspace,
            "http_repeater",
            &url,
        )
        .map_err(|e| anyhow!(e))?;
        let headers: Vec<(String, String)> = args
            .get("headers")
            .and_then(|v| v.as_object())
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let req = crate::repeater::ManualRequest {
            method: args
                .get("method")
                .and_then(|v| v.as_str())
                .unwrap_or("GET")
                .to_string(),
            url,
            headers,
            body: args
                .get("body")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            follow_redirects: args
                .get("follow_redirects")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        };
        let resp = crate::repeater::send(req).await.map_err(|e| anyhow!(e))?;
        Ok(json!(resp))
    }

    /// Live URL Scanner — uses browser to fetch content then passes to BugTraceAI
    pub(crate) async fn handle_apex_scan_url(&self, url: &str) -> Result<Value> {
        // Scope gate: only scan hosts inside an authorized, approved engagement.
        crate::domain::security::scope::web_target::authorize_url(
            &self.mcp_registry.guard,
            &self.get_root_path(),
            "apex_scan_url",
            url,
        )
        .map_err(|e| anyhow!(e))?;
        let browser_state = &self.browser_state;

        // 1. Fetch content using the stealth browser
        browser_state
            .ensure_started()
            .await
            .map_err(|e| anyhow!("browser start failed: {e}"))?;
        println!("[APEX-SCAN] Navigating to {} for live audit...", url);
        browser_state
            .cmd("navigate", json!({ "url": url }), 60)
            .await
            .map_err(|e| anyhow!("navigate failed: {e}"))?;
        browser_state.refresh_cache(url).await;

        let mut browser_lock = browser_state.browser.lock().await;
        let browser_wrapper = browser_lock
            .as_mut()
            .ok_or_else(|| anyhow!("Browser not launched"))?;
        let session = &mut browser_wrapper.0;

        let html = session.html.clone();
        let text = session.text.clone();

        drop(browser_lock); // Release browser lock

        // 2. Wrap into a "pseudo-code" or report format for BugTraceAI
        let combined_context = format!(
            "TARGET URL: {}\n\nDOM STRUCTURE:\n{}\n\nVISIBLE TEXT:\n{}",
            url, html, text
        );

        // 3. Invoke Red Team scan on the extracted web context
        println!("[APEX-SCAN] Analyzing live content with BugTraceAI-Apex...");
        let apex_guard = self.apex.lock().await;
        let apex = apex_guard
            .as_ref()
            .ok_or_else(|| anyhow!("APEX not initialized"))?;

        let report = apex
            .red_team()
            .scan(crate::apex_red_team::RedTeamScanRequest {
                target_code: combined_context,
                file_path: url.to_string(),
                language: "web_content".to_string(),
                scan_depth: crate::apex_red_team::ScanDepth::Deep,
                focus_areas: vec![
                    "XSS".to_string(),
                    "SQLi".to_string(),
                    "CSRF".to_string(),
                    "Auth Bypass".to_string(),
                ],
            })
            .await
            .map_err(|e| anyhow!(e))?;

        Ok(json!(report))
    }
}

/// Tool schemas for the offensive web tools, chained into the global set.
pub fn defs() -> Vec<ToolDefinition> {
    vec![
            td("http_intruder", "Parameterized brute-force / fuzz of one request (Burp-Intruder style): mark the injection point with § in the url/body/header, give a payload set, get back the results table with status/length anomalies flagged. Scope-guarded and per-call operator-approved — authorized in-scope targets only.",
               obj_schema(&["url", "payloads"], json!({
                   "method": str_prop("HTTP method (default GET)"),
                   "url": str_prop("Target URL; put § where each payload substitutes, e.g. https://host/login?user=admin&pass=§"),
                   "payloads": { "type": "array", "items": { "type": "string" }, "description": "Payload set substituted into §" },
                   "headers": { "type": "object", "description": "Extra request headers (values may contain §)" },
                   "body": str_prop("Request body (may contain §)"),
                   "grep": str_prop("Flag responses whose body contains this substring"),
                   "follow_redirects": { "type": "boolean" },
                   "concurrency": { "type": "integer", "description": "Parallel requests 1-50 (default 10)" }
               }))),
            td("http_repeater", "Send one crafted HTTP request and get the full response back (status, headers, body) — the manual request workbench for probing/replaying. Scope-guarded; authorized in-scope targets only.",
               obj_schema(&["url"], json!({
                   "method": str_prop("HTTP method (default GET)"),
                   "url": str_prop("Target URL"),
                   "headers": { "type": "object", "description": "Request headers" },
                   "body": str_prop("Request body"),
                   "follow_redirects": { "type": "boolean" }
               }))),
            td("apex_scan_url", "Scan a URL with APEX.",
               obj_schema(&["url"], json!({ "url": str_prop("URL") }))),
    ]
}
