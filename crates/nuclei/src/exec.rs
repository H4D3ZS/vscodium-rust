//! The HTTP executor: run parsed templates against a base URL and report
//! matches. Sends real requests, so the caller must scope-authorize the target
//! first. Response bodies are capped and concurrency is bounded.

use crate::matcher::{run_matchers, Response};
use crate::template::{HttpRequest, Template};
use crate::{run_extractors, MAX_BODY_BYTES, USER_AGENT};
use futures::stream::StreamExt;
use serde::Serialize;
use std::time::Duration;

const SCAN_TIMEOUT: Duration = Duration::from_secs(15);
const CONCURRENCY: usize = 25;

/// A template match against a target.
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub template_id: String,
    pub name: String,
    pub severity: String,
    pub matched_at: String,
    pub extracted: Vec<String>,
}

/// Substitute the common nuclei path variables against a base URL.
pub fn render_path(path: &str, base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    path.replace("{{BaseURL}}", base)
        .replace("{{RootURL}}", base)
}

/// Scan `base_url` with every template concurrently; returns all findings.
/// Takes owned data so the returned future borrows no caller locals, keeping it
/// `Send` when awaited deep inside the agent loop.
pub async fn scan_all(base_url: String, templates: Vec<Template>) -> Vec<Finding> {
    let client = client();
    futures::stream::iter(templates)
        .map(|tmpl| {
            let client = client.clone();
            let base = base_url.clone();
            async move { scan(&base, &tmpl, &client).await }
        })
        .buffer_unordered(CONCURRENCY)
        .collect::<Vec<Option<Finding>>>()
        .await
        .into_iter()
        .flatten()
        .collect()
}

/// Scan one template; returns the first match (nuclei's stop-at-first-match).
pub async fn scan(base_url: &str, tmpl: &Template, client: &reqwest::Client) -> Option<Finding> {
    for req in &tmpl.http {
        for path in &req.path {
            let url = render_path(path, base_url);
            let Some(resp) = fetch(client, req, &url).await else {
                continue;
            };
            if run_matchers(&req.matchers, req.matchers_condition, &resp) {
                return Some(Finding {
                    template_id: tmpl.id.clone(),
                    name: tmpl.info.name.clone(),
                    severity: tmpl.info.severity.clone(),
                    matched_at: url,
                    extracted: run_extractors(&req.extractors, &resp),
                });
            }
        }
    }
    None
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(SCAN_TIMEOUT)
        .redirect(reqwest::redirect::Policy::limited(5))
        // Authorized scanning: accept invalid/self-signed certs so in-scope
        // hosts with broken TLS are still reachable (and flagged by templates).
        .danger_accept_invalid_certs(true)
        .build()
        .unwrap_or_default()
}

async fn fetch(client: &reqwest::Client, req: &HttpRequest, url: &str) -> Option<Response> {
    let method = reqwest::Method::from_bytes(req.method.to_uppercase().as_bytes()).ok()?;
    let mut builder = client.request(method, url);
    for (name, value) in &req.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    if let Some(body) = &req.body {
        builder = builder.body(body.clone());
    }
    let resp = builder.send().await.ok()?;
    let status = resp.status().as_u16();
    let headers = resp
        .headers()
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_ascii_lowercase(),
                v.to_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    let bytes = resp.bytes().await.ok()?;
    let capped = &bytes[..bytes.len().min(MAX_BODY_BYTES)];
    Some(Response {
        status,
        headers,
        body: String::from_utf8_lossy(capped).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_path_substitutes_baseurl_and_trims_trailing_slash() {
        assert_eq!(
            render_path("{{BaseURL}}/admin", "https://x.example.com/"),
            "https://x.example.com/admin"
        );
        assert_eq!(
            render_path("{{RootURL}}/", "http://h.test"),
            "http://h.test/"
        );
    }
}
