//! Native same-host web crawler — a native `katana`. Breadth-first from a seed
//! URL, fetching pages with bounded concurrency, keeping only same-host and
//! previously-unseen links, and collecting the forms found along the way.
//!
//! The link/form extraction and the same-host test are pure and offline
//! ([`extract_links`], [`extract_forms`], [`same_host`], all unit-tested); only
//! [`crawl`] performs network I/O. Authorization is the caller's responsibility:
//! only crawl a host the engagement scope guard (`engine::domain::security::
//! scope`) has already cleared. Output is bounded by `max_pages` and every
//! response body is capped at [`MAX_BODY_BYTES`].

mod extract;

pub use extract::{extract_forms, extract_links, same_host, Form};

use futures::stream::StreamExt;
use serde::Serialize;
use std::collections::HashSet;
use std::time::Duration;

/// Per-page HTTP timeout.
const CRAWL_TIMEOUT: Duration = Duration::from_secs(15);
/// Max bytes read from any one page body (caps memory per fetch, ~2 MB).
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Generic client identifier — never leaks operator identity.
const USER_AGENT: &str = "vscodium-rust-katana";

/// The result of a crawl: the same-host URLs visited and the unique forms found.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CrawlResult {
    pub urls: Vec<String>,
    pub forms: Vec<Form>,
}

/// Breadth-first same-host crawl from `base_url`.
///
/// Fetches at most `max_pages` pages, descends at most `max_depth` link hops
/// from the seed (depth 0 is the seed itself), and runs at most `concurrency`
/// fetches at once. Only same-host, not-yet-seen links are followed; URLs are
/// deduplicated by their fragment-stripped form and forms by action+method.
///
/// Performs network I/O. Authorize the host first.
pub async fn crawl(
    base_url: &str,
    max_pages: usize,
    max_depth: usize,
    concurrency: usize,
) -> CrawlResult {
    let mut result = CrawlResult::default();
    let Ok(base) = url::Url::parse(base_url.trim()) else {
        return result;
    };
    if max_pages == 0 {
        return result;
    }
    let client = client();
    let concurrency = concurrency.max(1);

    let mut seen: HashSet<String> = HashSet::new();
    let mut seen_forms: HashSet<(String, String)> = HashSet::new();
    let seed = normalize_url(&base);
    seen.insert(seed.clone());
    let mut frontier = vec![seed];
    let mut depth = 0usize;

    while !frontier.is_empty() && depth <= max_depth && result.urls.len() < max_pages {
        let budget = max_pages - result.urls.len();
        let batch: Vec<String> = frontier.iter().take(budget).cloned().collect();

        let pages: Vec<Page> = futures::stream::iter(batch)
            .map(|u| {
                let client = client.clone();
                async move { fetch_page(&client, u).await }
            })
            .buffer_unordered(concurrency)
            .collect()
            .await;

        let mut next = Vec::new();
        for page in pages {
            result.urls.push(page.url);
            for form in page.forms {
                let key = (form.action.clone(), form.method.clone());
                if seen_forms.insert(key) {
                    result.forms.push(form);
                }
            }
            for link in page.links {
                if !same_host(&link, base.as_str()) {
                    continue;
                }
                let Ok(u) = url::Url::parse(&link) else {
                    continue;
                };
                let norm = normalize_url(&u);
                if seen.insert(norm.clone()) {
                    next.push(norm);
                }
            }
        }
        frontier = next;
        depth += 1;
    }
    result
}

/// One fetched page: the URL requested and what was extracted from its body.
struct Page {
    url: String,
    links: Vec<String>,
    forms: Vec<Form>,
}

/// Fetch one page and extract its links (resolved against the final URL after
/// redirects) and forms. Any network/decode failure yields no links or forms.
async fn fetch_page(client: &reqwest::Client, url: String) -> Page {
    let parsed = async {
        let resp = client.get(&url).send().await.ok()?;
        let base = resp.url().clone();
        let body = resp.bytes().await.ok()?;
        let capped = &body[..body.len().min(MAX_BODY_BYTES)];
        let html = String::from_utf8_lossy(capped);
        Some((extract_links(&html, &base), extract_forms(&html)))
    }
    .await;
    let (links, forms) = parsed.unwrap_or_default();
    Page { url, links, forms }
}

/// Fragment-stripped string form, the crawl's dedup identity for a URL.
fn normalize_url(u: &url::Url) -> String {
    let mut u = u.clone();
    u.set_fragment(None);
    u.to_string()
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(CRAWL_TIMEOUT)
        .redirect(reqwest::redirect::Policy::limited(10))
        // Authorized recon: accept invalid/self-signed certs so misconfigured
        // but live in-scope hosts are still crawled (matches recon's httpx).
        .danger_accept_invalid_certs(true)
        .build()
        .unwrap_or_default()
}
