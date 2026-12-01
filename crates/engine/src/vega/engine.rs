//! APEX Vega HTTP scan engine.
//!
//! Orchestrates baseline fetch, probe rounds for the native injection rules, and
//! the passive rules over every response that matters.

use crate::vega::model::{Alert, HttpRequest, HttpResponse, PathState};
use crate::vega::rules::{Driver, InjectionRule, Registry, Session, MAX_ROUNDS};
use std::collections::HashSet;
use std::time::Duration;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);

pub(crate) fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Active/passive scan orchestrator.
pub struct ScanEngine {
    client: reqwest::Client,
}

impl Default for ScanEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ScanEngine {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(DEFAULT_TIMEOUT)
            .redirect(reqwest::redirect::Policy::limited(5))
            .user_agent("APEX-Vega/1.0 (authorized security testing)")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { client }
    }

    pub fn with_client(client: reqwest::Client) -> Self {
        Self { client }
    }

    /// Run every passive rule against one request/response pair.
    pub fn run_passive(&self, request: &HttpRequest, response: &HttpResponse) -> Vec<Alert> {
        let ts = now_ms();
        let findings = Registry::builtin().run_passive(request, response);
        findings.into_iter().map(|f| f.into_alert(ts)).collect()
    }

    /// Full probe loop for one injection rule on one path: the rule's probes are
    /// fetched, answers fed back (it may ask for more), until it stops submitting.
    /// Bounded by the driver's fetch and round caps.
    pub async fn run_injection_rule(
        &self,
        rule: &dyn InjectionRule,
        ps: &PathState,
        baseline: &HttpResponse,
    ) -> Vec<Alert> {
        let mut driver = Driver::new(rule, ps, baseline.clone());
        for _ in 0..MAX_ROUNDS {
            let batch = driver.next_batch();
            if batch.is_empty() {
                break;
            }
            let mut answered = Vec::with_capacity(batch.len());
            for probe in batch {
                let res = self
                    .fetch(&probe.req)
                    .await
                    .unwrap_or_else(|e| HttpResponse {
                        fetch_fail: true,
                        body: e,
                        ..Default::default()
                    });
                answered.push((probe, res));
            }
            driver.deliver(answered);
        }
        let outcome = driver.finish();
        let ts = now_ms();
        let mut seen: HashSet<String> = outcome.findings.iter().map(|f| f.key.clone()).collect();
        let mut alerts: Vec<Alert> = outcome
            .findings
            .into_iter()
            .map(|f| f.into_alert(ts))
            .collect();
        // Folded passive checks on the responses the rule asked about.
        for idx in outcome.checks {
            let Some((_, req, res)) = outcome.saved.iter().find(|(i, _, _)| *i == idx) else {
                continue;
            };
            for a in self.run_passive(req, res) {
                if a.key.is_empty() || seen.insert(a.key.clone()) {
                    alerts.push(a);
                }
            }
        }
        alerts
    }

    /// Run several injection rules against one path, fetching the baseline once.
    pub async fn run_injection_rules(
        &self,
        rules: &[&dyn InjectionRule],
        ps: &PathState,
    ) -> Vec<Alert> {
        let Ok(req) = baseline_request(ps) else {
            return Vec::new();
        };
        let Ok(baseline) = self.fetch(&req).await else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for rule in rules {
            out.extend(self.run_injection_rule(*rule, ps, &baseline).await);
        }
        out
    }

    /// Built-in, deterministic error-based SQL injection check for one path
    /// state. Sends the unaltered request once, then a handful of
    /// syntax-breaking payloads on the active parameter, and raises a
    /// high-confidence alert if a DB error string appears that the baseline
    /// lacked. Stops at the first hit per param.
    pub async fn run_error_based_sqli(&self, ps: &PathState) -> Option<Alert> {
        use crate::vega::error_based::{detect_sql_error, sql_alert, SQL_PROBE_PAYLOADS};

        let param = ps.fuzzable_parameter()?.name.clone();
        let baseline = self.fetch(&baseline_request(ps).ok()?).await.ok()?;
        if baseline.fetch_fail {
            return None;
        }
        let resource = ps.uri.split('?').next().unwrap_or(&ps.uri).to_string();

        for payload in SQL_PROBE_PAYLOADS {
            let Some(req) = altered_request(ps, payload, true) else {
                continue;
            };
            let Ok(res) = self.fetch(&req).await else {
                continue;
            };
            if let Some(sig) = detect_sql_error(&baseline, &res) {
                return Some(sql_alert(&resource, &param, sig, &res.body, now_ms()));
            }
        }
        None
    }

    pub async fn fetch(&self, req: &HttpRequest) -> Result<HttpResponse, String> {
        let method = if req.method.is_empty() {
            "GET".to_string()
        } else {
            req.method.to_uppercase()
        };
        let mut builder = self.client.request(
            reqwest::Method::from_bytes(method.as_bytes())
                .map_err(|e| format!("bad method: {e}"))?,
            &req.uri,
        );
        for (k, v) in &req.headers {
            builder = builder.header(k.as_str(), v.as_str());
        }
        if !req.body.is_empty() {
            builder = builder.body(req.body.clone());
        }

        let started = std::time::Instant::now();
        match builder.send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let headers: Vec<(String, String)> = resp
                    .headers()
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
                    .collect();
                let body = resp.text().await.unwrap_or_default();
                Ok(HttpResponse {
                    status,
                    headers,
                    body,
                    fetch_fail: false,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                })
            }
            Err(e) => Ok(HttpResponse {
                status: 0,
                fetch_fail: true,
                body: e.to_string(),
                elapsed_ms: started.elapsed().as_millis() as u64,
                ..Default::default()
            }),
        }
    }
}

/// Request that fuzzes the active parameter while preserving every sibling field
/// (login and search forms reject requests that drop password, CSRF token, ...).
pub fn altered_request(ps: &PathState, payload: &str, append: bool) -> Option<HttpRequest> {
    Session::new(ps, HttpResponse::default()).altered(payload, append)
}

/// Baseline (unaltered) request: sends the full parameter set exactly as
/// harvested, so the baseline response is directly comparable to the fuzzed ones.
fn baseline_request(ps: &PathState) -> Result<HttpRequest, String> {
    let encoded = ps
        .params
        .iter()
        .map(|p| {
            format!(
                "{}={}",
                urlencoding::encode(&p.name),
                urlencoding::encode(&p.value)
            )
        })
        .collect::<Vec<_>>()
        .join("&");

    let base = ps.uri.split('?').next().unwrap_or(&ps.uri);

    if ps.is_post_target {
        let mut req = HttpRequest {
            method: "POST".into(),
            uri: base.to_string(),
            body: encoded,
            ..Default::default()
        };
        req.add_header("Content-Type", "application/x-www-form-urlencoded");
        Ok(req)
    } else if encoded.is_empty() {
        Ok(HttpRequest {
            method: "GET".into(),
            uri: ps.uri.clone(),
            ..Default::default()
        })
    } else {
        Ok(HttpRequest {
            method: "GET".into(),
            uri: format!("{base}?{encoded}"),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vega::model::{FuzzableParam, ParamLocation};
    use axum::{extract::Query, routing::get, Router};
    use std::collections::HashMap;
    use std::net::SocketAddr;

    async fn sqli_handler(Query(params): Query<HashMap<String, String>>) -> String {
        let id = params.get("id").cloned().unwrap_or_default();
        if id.contains("1=1") {
            return "users: alice,bob,charlie".repeat(8);
        }
        if id.contains("1=2") {
            return "error: no results".into();
        }
        if id.contains("vega-xss-") {
            return format!("<html>{id}</html>");
        }
        format!("ok id={id}")
    }

    async fn start_test_server() -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let app = Router::new().route("/sqli", get(sqli_handler));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.ok();
        });
        (addr, handle)
    }

    fn path_state(addr: SocketAddr) -> PathState {
        PathState {
            uri: format!("http://{addr}/sqli?id=1"),
            params: vec![FuzzableParam {
                name: "id".into(),
                value: "1".into(),
                location: ParamLocation::Query,
            }],
            fuzz_index: Some(0),
            ..Default::default()
        }
    }

    /// Every default-enabled rule must run end to end against a live target.
    #[tokio::test]
    async fn all_default_injection_rules_run_end_to_end() {
        let (addr, _srv) = start_test_server().await;
        let engine = ScanEngine::new();
        let ps = path_state(addr);
        let rules: Vec<&dyn InjectionRule> = Registry::builtin()
            .injection
            .iter()
            .filter(|r| r.default_enabled())
            .map(|r| r.as_ref())
            .collect();
        assert!(rules.len() >= 13);
        let alerts = engine.run_injection_rules(&rules, &ps).await;
        assert!(alerts.iter().any(|a| a.type_key == "vinfo-sql-inject"));
    }

    #[tokio::test]
    async fn sql_text_injection_detects_differential() {
        let (addr, _srv) = start_test_server().await;
        let engine = ScanEngine::new();
        let rule = Registry::builtin()
            .injection_rule("sql-text-injection")
            .unwrap();
        let baseline = engine
            .fetch(&baseline_request(&path_state(addr)).unwrap())
            .await
            .unwrap();
        let alerts = engine
            .run_injection_rule(rule, &path_state(addr), &baseline)
            .await;
        assert!(
            alerts.iter().any(|a| a.type_key == "vinfo-sql-inject"),
            "expected SQL injection alert, got: {:?}",
            alerts.iter().map(|a| &a.type_key).collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn xss_injection_detects_reflection() {
        let (addr, _srv) = start_test_server().await;
        let engine = ScanEngine::new();
        let rule = Registry::builtin().injection_rule("xss-injection").unwrap();
        let baseline = engine
            .fetch(&baseline_request(&path_state(addr)).unwrap())
            .await
            .unwrap();
        let alerts = engine
            .run_injection_rule(rule, &path_state(addr), &baseline)
            .await;
        assert!(
            alerts.iter().any(|a| a.type_key.contains("xss")),
            "expected XSS alert"
        );
    }

    #[test]
    fn passive_rules_flag_header_misconfiguration() {
        let req = HttpRequest {
            uri: "http://target.test/api".into(),
            ..Default::default()
        };
        let res = HttpResponse {
            status: 200,
            headers: vec![("Access-Control-Allow-Origin".into(), "*".into())],
            ..Default::default()
        };
        let alerts = ScanEngine::new().run_passive(&req, &res);
        assert!(alerts
            .iter()
            .any(|a| a.type_key == "vinfo-insecure-cors-ac"));
    }

    #[test]
    fn mutates_query_param() {
        let ps = PathState {
            uri: "http://t.test/page?id=1".into(),
            params: vec![FuzzableParam {
                name: "id".into(),
                value: "1".into(),
                location: ParamLocation::Query,
            }],
            fuzz_index: Some(0),
            ..Default::default()
        };
        let req = altered_request(&ps, "' AND 1=1 -- ", true).unwrap();
        let decoded = urlencoding::decode(&req.uri).unwrap().to_string();
        assert!(decoded.contains("1' AND 1=1"));
    }

    #[test]
    fn post_sends_all_sibling_params() {
        let mk = |n: &str, v: &str| FuzzableParam {
            name: n.into(),
            value: v.into(),
            location: ParamLocation::Post,
        };
        let ps = PathState {
            uri: "http://t.test/login".into(),
            is_post_target: true,
            params: vec![mk("username", "admin"), mk("password", "pw")],
            fuzz_index: Some(0),
            ..Default::default()
        };
        let req = altered_request(&ps, "'", true).unwrap();
        assert_eq!(req.method, "POST");
        assert!(req.body.contains("username=admin%27"));
        assert!(
            req.body.contains("password=pw"),
            "sibling field must be sent"
        );
    }
}
