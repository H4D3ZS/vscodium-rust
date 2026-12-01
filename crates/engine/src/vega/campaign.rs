//! Vega scan campaign — crawl → injection + passive modules → deduped alerts.

use crate::vega::crawler::{crawl, CrawlConfig};
use crate::vega::engine::ScanEngine;
use crate::vega::model::{Alert, PathState};
use crate::vega::rules::{InjectionRule, Registry};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;
use tokio::sync::Semaphore;

/// The default injection set: every injection rule that is not flagged as slow or
/// aggressive (timing sleeps, format-string and integer-boundary probes).
pub fn default_injection_modules() -> Vec<String> {
    let mut ids: Vec<String> =
        Registry::builtin().injection.iter().filter(|r| r.default_enabled()).map(|r| r.id().to_string()).collect();
    ids.sort();
    ids
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VegaModuleInfo {
    pub id: String,
    pub name: String,
    pub category: String,
    pub kind: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VegaScanOptions {
    pub target_url: String,
    pub authorized: bool,
    pub max_pages: Option<usize>,
    pub max_depth: Option<u32>,
    pub injection_modules: Option<Vec<String>>,
    pub run_passive: Option<bool>,
    /// Opt-in: run a local-LLM second pass to flag likely false positives.
    pub ai_triage: Option<bool>,
    pub ai_model: Option<String>,
    pub inference_url: Option<String>,
    /// Optional `Cookie:` header value sent on every request, e.g.
    /// `PHPSESSID=abc; security=low`. Lets the scanner reach pages behind a
    /// login (paste a session from an authenticated browser).
    pub session_cookie: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VegaScanProgress {
    pub phase: String,
    pub paths_total: usize,
    pub paths_done: usize,
    pub alerts_found: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VegaScanResult {
    pub target: String,
    pub paths_scanned: usize,
    pub modules_run: usize,
    pub alerts: Vec<Alert>,
    pub duration_ms: u64,
    /// Per-alert LLM triage verdicts (CONFIRMED / LIKELY / FALSE_POSITIVE),
    /// keyed by the same order as `alerts`. Empty when AI triage is off.
    #[serde(default)]
    pub ai_triage: Vec<String>,
}

pub fn list_modules() -> Vec<VegaModuleInfo> {
    let reg = Registry::builtin();
    let mut out: Vec<VegaModuleInfo> = reg
        .injection
        .iter()
        .map(|r| VegaModuleInfo {
            id: r.id().into(),
            name: r.name().into(),
            category: "Injection Modules".into(),
            kind: "injection".into(),
            path: String::new(),
        })
        .chain(reg.response.iter().map(|r| VegaModuleInfo {
            id: r.id().into(),
            name: r.name().into(),
            category: "Response Processors".into(),
            kind: "passive".into(),
            path: String::new(),
        }))
        .collect();
    out.sort_by(|a, b| a.category.cmp(&b.category).then(a.name.cmp(&b.name)));
    out
}

/// Accept bare rule ids, and the legacy `injection/<id>.js` form.
fn normalize_id(raw: &str) -> &str {
    let name = raw.rsplit('/').next().unwrap_or(raw);
    name.strip_suffix(".js").unwrap_or(name)
}

fn assert_authorized(opts: &VegaScanOptions) -> Result<(), String> {
    if !opts.authorized {
        return Err(
            "Authorized testing required — confirm you have permission to scan this target."
                .into(),
        );
    }
    if !opts.target_url.starts_with("http://") && !opts.target_url.starts_with("https://") {
        return Err("Target must be a valid http(s) URL".into());
    }
    Ok(())
}

pub async fn run_campaign(opts: VegaScanOptions) -> Result<VegaScanResult, String> {
    assert_authorized(&opts)?;
    let started = std::time::Instant::now();

    // One client shared by the crawler and the scan engine so an operator-
    // supplied session cookie reaches every request (authenticated scanning).
    let mut headers = reqwest::header::HeaderMap::new();
    if let Some(cookie) = opts.session_cookie.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if let Ok(val) = reqwest::header::HeaderValue::from_str(cookie) {
            headers.insert(reqwest::header::COOKIE, val);
        }
    }
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::limited(5))
        .user_agent("APEX-Vega/1.0 (authorized security testing)")
        .default_headers(headers)
        .build()
        .map_err(|e| e.to_string())?;

    let engine = Arc::new(ScanEngine::with_client(http.clone()));

    let crawl_cfg = CrawlConfig {
        seed: opts.target_url.clone(),
        max_pages: opts.max_pages.unwrap_or(32),
        max_depth: opts.max_depth.unwrap_or(2),
        same_host_only: true,
    };

    // Run injection modules on every crawled path. Modules self-gate the Vega
    // way: differential/injection probes act only when `ps.isParametric()`,
    // while root-path probes (http-trace) act on parameterless paths. This is
    // how Vega drives its scan — each module decides whether a path is relevant.
    let paths: Vec<PathState> = crawl(&http, &crawl_cfg).await?;

    let wanted: Vec<String> = opts
        .injection_modules
        .clone()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(default_injection_modules);
    let rules: Vec<&'static dyn InjectionRule> = wanted
        .iter()
        .filter_map(|id| Registry::builtin().injection_rule(normalize_id(id)))
        .collect();

    let sem = Arc::new(Semaphore::new(4));
    let mut alert_keys = HashSet::new();
    let mut all_alerts = Vec::new();
    let paths_scanned = paths.len();

    let mut tasks = Vec::new();
    for ps in paths {
        let eng = engine.clone();
        let mods = rules.clone();
        let permit = sem.clone().acquire_owned().await.map_err(|e| e.to_string())?;
        tasks.push(tokio::spawn(async move {
            let _p = permit;
            let mut local = Vec::new();
            // Deterministic error-based SQLi probe first — highest confidence,
            // independent of the differential rules. Needs a fuzzable param.
            if ps.is_parametric() {
                if let Some(alert) = eng.run_error_based_sqli(&ps).await {
                    local.push(alert);
                }
            }
            // All injection rules share one baseline fetch for this path.
            local.extend(eng.run_injection_rules(&mods, &ps).await);
            local
        }));
    }

    for t in tasks {
        if let Ok(alerts) = t.await {
            for a in alerts {
                let dedupe = if a.key.is_empty() {
                    format!("{}:{}", a.type_key, a.resource)
                } else {
                    a.key.clone()
                };
                if alert_keys.insert(dedupe) {
                    all_alerts.push(a);
                }
            }
        }
    }

    if opts.run_passive.unwrap_or(true) {
        let req = crate::vega::model::HttpRequest {
            uri: opts.target_url.clone(),
            ..Default::default()
        };
        let resp = engine.fetch(&req).await?;
        for a in engine.run_passive(&req, &resp) {
            let dedupe = if a.key.is_empty() { format!("{}:{}", a.type_key, a.resource) } else { a.key.clone() };
            if alert_keys.insert(dedupe) {
                all_alerts.push(a);
            }
        }
    }

    all_alerts.sort_by_key(|a| std::cmp::Reverse(a.severity));

    // Optional local-LLM second pass: triage each finding as CONFIRMED / LIKELY /
    // FALSE_POSITIVE so the operator can prioritise real bugs first. Bounded and
    // best-effort — a model timeout never fails the scan.
    let ai_triage = if opts.ai_triage.unwrap_or(false) && !all_alerts.is_empty() {
        run_ai_triage(&all_alerts, &opts).await
    } else {
        Vec::new()
    };

    Ok(VegaScanResult {
        target: opts.target_url,
        paths_scanned,
        modules_run: rules.len(),
        alerts: all_alerts,
        duration_ms: started.elapsed().as_millis() as u64,
        ai_triage,
    })
}

/// Best-effort LLM triage of findings. Caps work to the top 25 alerts so a big
/// scan can't stall behind hundreds of model calls.
async fn run_ai_triage(alerts: &[Alert], opts: &VegaScanOptions) -> Vec<String> {
    use crate::vega::modern::{AiAssistConfig, VegaAiAssist};

    let mut cfg = AiAssistConfig::default();
    if let Some(m) = opts.ai_model.clone() {
        if !m.trim().is_empty() {
            cfg.model = m;
        }
    }
    if let Some(u) = opts.inference_url.clone() {
        if !u.trim().is_empty() {
            cfg.inference_url = u;
        }
    }
    let mut assist = VegaAiAssist::new(cfg);

    // Probe once. If the local model is unreachable (complete-offline), disable the model
    // path so triage_finding uses the deterministic heuristic without paying a
    // failed-request round trip per alert.
    if !assist.reachable().await {
        assist.set_enabled(false);
    }

    let mut verdicts = Vec::with_capacity(alerts.len());
    for (i, a) in alerts.iter().enumerate() {
        if i >= 25 {
            verdicts.push("SKIPPED".into());
            continue;
        }
        let snippet: String = a.output.chars().take(600).collect();
        let verdict = assist
            .triage_finding(&a.type_key, &a.output, &snippet)
            .await
            .unwrap_or_else(|_| "UNKNOWN".into());
        verdicts.push(verdict);
    }
    verdicts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_injection_modules() {
        let mods = list_modules();
        assert!(mods.iter().any(|m| m.id.contains("sql-text-injection")));
    }
}
