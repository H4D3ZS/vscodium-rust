//! Active HTTP probing — a native `httpx`. Given hosts (typically the output of
//! [`crate::enumerate`]), probe each over https then http, follow redirects, and
//! report status, final URL, page title and a couple of fingerprint headers.
//! The caller must scope-authorize the hosts first: this sends real requests.

use crate::{short, MAX_BODY_BYTES, USER_AGENT};
use futures::stream::StreamExt;
use serde::Serialize;
use std::time::Duration;

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const CONCURRENCY: usize = 50;

/// One probed host.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Probe {
    pub host: String,
    pub alive: bool,
    pub url: Option<String>,
    pub status: Option<u16>,
    pub title: Option<String>,
    pub server: Option<String>,
    pub content_type: Option<String>,
    pub content_length: Option<u64>,
    pub error: Option<String>,
}

/// Probe each host concurrently (bounded by [`CONCURRENCY`]). Network I/O;
/// authorize the hosts first.
pub async fn probe(hosts: Vec<String>) -> Vec<Probe> {
    let client = client();
    futures::stream::iter(hosts)
        .map(|host| {
            let client = client.clone();
            async move { probe_one(&client, &host).await }
        })
        .buffer_unordered(CONCURRENCY)
        .collect()
        .await
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(PROBE_TIMEOUT)
        .redirect(reqwest::redirect::Policy::limited(10))
        // Authorized recon: accept invalid/self-signed certs so misconfigured
        // but live in-scope hosts are still surfaced (bad TLS is itself a finding).
        .danger_accept_invalid_certs(true)
        .build()
        .unwrap_or_default()
}

async fn probe_one(client: &reqwest::Client, host: &str) -> Probe {
    for scheme in ["https", "http"] {
        if let Ok(probe) = fetch(client, host, scheme).await {
            return probe;
        }
    }
    Probe {
        host: host.to_string(),
        alive: false,
        error: Some("no response on https or http".into()),
        ..Default::default()
    }
}

async fn fetch(client: &reqwest::Client, host: &str, scheme: &str) -> Result<Probe, String> {
    let resp = client
        .get(format!("{scheme}://{host}"))
        .send()
        .await
        .map_err(|e| short(&e.to_string()))?;
    let status = resp.status().as_u16();
    let url = resp.url().to_string();
    let server = header(&resp, "server");
    let content_type = header(&resp, "content-type");
    let content_length = resp.content_length();
    let body = resp.bytes().await.unwrap_or_default();
    let capped = &body[..body.len().min(MAX_BODY_BYTES)];
    Ok(Probe {
        host: host.to_string(),
        alive: true,
        url: Some(url),
        status: Some(status),
        title: extract_title(&String::from_utf8_lossy(capped)),
        server,
        content_type,
        content_length,
        error: None,
    })
}

fn header(resp: &reqwest::Response, name: &str) -> Option<String> {
    resp.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(200).collect())
}

/// Extract and tidy the document `<title>` (case-insensitive, attribute-aware,
/// whitespace-collapsed). Pure and offline.
pub fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let open = lower.find("<title")?;
    let gt = lower[open..].find('>')? + open + 1;
    let end = lower[gt..].find("</title>")? + gt;
    let text = html
        .get(gt..end)?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then(|| text.chars().take(200).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_title_handles_attrs_whitespace_and_absence() {
        assert_eq!(
            extract_title("<html><head><TITLE id=x>  Hello   World </TITLE>").as_deref(),
            Some("Hello World")
        );
        assert_eq!(extract_title("<html><body>no title</body>"), None);
        assert_eq!(extract_title("<title></title>"), None);
    }
}
