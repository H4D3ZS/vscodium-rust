//! Native recon tools, backed by the `recon` crate: passive subdomain
//! enumeration (`recon_subdomains`, Passive tier) and active HTTP probing
//! (`recon_probe`, Active tier). Every call is scope-guarded to an authorized,
//! operator-approved engagement before any network I/O, and dispatched here via
//! [`RECON_TOOLS`] so the central router stays a single arm.

use super::registry::{AiTools, ToolDefinition};
use super::schemas::{obj_schema, str_prop, td};
use crate::domain::security::scope::{probe_target, recon_target, scan_target, web_target};
use anyhow::Result;
use serde_json::{json, Value};
use std::path::PathBuf;

/// Soft cap on hosts probed in one `recon_probe` call (bounds work + memory).
const MAX_PROBE_TARGETS: usize = 2000;

/// Agent tool names routed to [`AiTools::handle_recon_tool`].
pub const RECON_TOOLS: &[&str] = &[
    "recon_subdomains",
    "recon_probe",
    "nuclei_scan",
    "recon_crawl",
];

impl AiTools {
    /// Dispatch a recon tool by name (see [`RECON_TOOLS`]).
    pub(crate) async fn handle_recon_tool(&self, name: &str, args: Value) -> Result<Value> {
        match name {
            "recon_subdomains" => self.handle_recon_subdomains(args).await,
            "recon_probe" => self.handle_recon_probe(args).await,
            "nuclei_scan" => self.handle_nuclei_scan(args).await,
            "recon_crawl" => self.handle_recon_crawl(args).await,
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

    /// Template-based vulnerability scan (native nuclei engine) against one
    /// in-scope URL. Intrusive tier. Templates come from `templates_dir` or the
    /// fetched corpus; an optional `tags` substring filters them.
    async fn handle_nuclei_scan(&self, args: Value) -> Result<Value> {
        let Some(target) = args.get("target").and_then(Value::as_str) else {
            return Ok(
                json!({ "status": "error", "error": "missing 'target' (a URL like https://host)" }),
            );
        };
        let target = target.to_string();
        let workspace = self.get_root_path();
        let guard = &self.mcp_registry.guard;
        if let Err(message) = scan_target::authorize_scan(guard, &workspace, "nuclei_scan", &target)
        {
            return Ok(json!({ "status": "denied", "message": message }));
        }
        let dir = args
            .get("templates_dir")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .or_else(|| {
                dirs::config_dir().map(|d| d.join("vscodium-rust").join("nuclei-templates"))
            })
            .filter(|d| d.is_dir());
        let Some(dir) = dir else {
            return Ok(json!({
                "status": "error",
                "error": "no nuclei templates found. Pass 'templates_dir' (a nuclei-templates \
                          checkout), or fetch them with `cargo xtask setup --only nuclei-templates`."
            }));
        };
        let tag = args.get("tags").and_then(Value::as_str).map(str::to_string);
        let loaded = match tokio::task::spawn_blocking(move || {
            nuclei::load_dir(&dir, tag.as_deref())
        })
        .await
        {
            Ok(l) => l,
            Err(e) => {
                return Ok(
                    json!({ "status": "error", "error": format!("template load panicked: {e}") }),
                )
            }
        };
        let templates_loaded = loaded.templates.len();
        let templates_skipped = loaded.skipped;
        let findings = nuclei::scan_all(target.clone(), loaded.templates).await;
        let findings_json = serde_json::to_value(&findings).unwrap_or_else(|_| json!([]));
        Ok(json!({
            "status": "success",
            "target": target,
            "templates_loaded": templates_loaded,
            "templates_skipped": templates_skipped,
            "finding_count": findings.len(),
            "findings": findings_json,
        }))
    }

    /// Same-host web crawl (native katana) of an in-scope base URL. Active tier.
    /// Returns the discovered URLs and forms — the site map / attack surface.
    async fn handle_recon_crawl(&self, args: Value) -> Result<Value> {
        let Some(url) = args
            .get("url")
            .or_else(|| args.get("target"))
            .and_then(Value::as_str)
        else {
            return Ok(
                json!({ "status": "error", "error": "missing 'url' (a base URL like https://host)" }),
            );
        };
        let workspace = self.get_root_path();
        let guard = &self.mcp_registry.guard;
        if let Err(message) = web_target::authorize_url(guard, &workspace, "recon_crawl", url) {
            return Ok(json!({ "status": "denied", "message": message }));
        }
        let max_pages = args.get("max_pages").and_then(Value::as_u64).unwrap_or(200) as usize;
        let max_depth = args.get("max_depth").and_then(Value::as_u64).unwrap_or(3) as usize;
        let result = katana::crawl(url, max_pages, max_depth, 20).await;
        let url_count = result.urls.len();
        let form_count = result.forms.len();
        let result_json = serde_json::to_value(&result).unwrap_or_else(|_| json!({}));
        Ok(json!({
            "status": "success",
            "url": url,
            "url_count": url_count,
            "form_count": form_count,
            "result": result_json,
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
        td(
            "nuclei_scan",
            "Template-based vulnerability scan (native nuclei engine) of one in-scope URL against \
             the nuclei YAML template corpus. Reports matched templates with severity and \
             extracted data. Intrusive tier — sends template payloads; scope-guarded to an \
             authorized host. Templates come from 'templates_dir' or the fetched corpus; 'tags' \
             filters them (e.g. cve, exposure).",
            obj_schema(
                &["target"],
                json!({
                    "target": str_prop("Target URL to scan, e.g. https://host"),
                    "templates_dir": str_prop("Optional path to a nuclei-templates checkout"),
                    "tags": str_prop("Optional tag substring to filter templates (e.g. cve)")
                }),
            ),
        ),
        td(
            "recon_crawl",
            "Same-host web crawl (native katana) of a base URL — maps the attack surface, \
             returning discovered URLs and forms. Active tier, scope-guarded to the in-scope host.",
            obj_schema(
                &["url"],
                json!({
                    "url": str_prop("Base URL to crawl, e.g. https://host"),
                    "max_pages": { "type": "integer", "description": "Optional page cap (default 200)" },
                    "max_depth": { "type": "integer", "description": "Optional depth cap (default 3)" }
                }),
            ),
        ),
    ]
}
