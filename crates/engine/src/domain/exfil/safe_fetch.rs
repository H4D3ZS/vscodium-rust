//! SSRF-safe HTTP GET for agent tools.
//!
//! * TLS is always verified.
//! * Every hop (the first request and each redirect) is resolved here, all
//!   resolved addresses are checked against [`is_blocked_ip`], and the client is
//!   pinned to the checked addresses so DNS cannot change between check and use.
//! * Redirects are followed manually, at most `max_redirects` times.
//! * Hosts not on the allowlist need approval through [`approval::request`].
//! * The body is capped at `max_bytes`.

use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use url::Url;

use super::approval::{self, ApprovalHook, ApprovalKind};
use super::ip_filter::is_blocked_ip;

const UA: &str = "Mozilla/5.0 (compatible; vscodium-rust-agent)";

fn allowlist() -> &'static RwLock<HashSet<String>> {
    static A: OnceLock<RwLock<HashSet<String>>> = OnceLock::new();
    A.get_or_init(|| {
        let env = std::env::var("KORTEX_WEB_ALLOW").unwrap_or_default();
        RwLock::new(
            env.split(',')
                .map(|h| h.trim().to_ascii_lowercase())
                .filter(|h| !h.is_empty())
                .collect(),
        )
    })
}

/// Add a host to the user's allowlist (exact match or parent domain).
pub fn allow_host(host: &str) {
    if let Ok(mut a) = allowlist().write() {
        a.insert(host.trim().to_ascii_lowercase());
    }
}

/// True when `host` or a parent domain of it is allowlisted.
pub fn is_allowed_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let a = allowlist().read();
    let Ok(a) = a else { return false };
    let mut cur = host.as_str();
    loop {
        if a.contains(cur) {
            return true;
        }
        match cur.split_once('.') {
            Some((_, rest)) if rest.contains('.') => cur = rest,
            _ => return false,
        }
    }
}

/// Hosts the user has approved (allowlist plus approved prompts), sorted.
pub fn approved_hosts() -> Vec<String> {
    let mut v: Vec<String> = allowlist()
        .read()
        .map(|a| a.iter().cloned().collect())
        .unwrap_or_default();
    v.extend(approval::granted_subjects(ApprovalKind::WebHost));
    v.sort();
    v.dedup();
    v
}

/// Remove `host` from the allowlist and from remembered approvals.
pub fn remove_host(host: &str) {
    let host = host.trim().to_ascii_lowercase();
    if let Ok(mut a) = allowlist().write() {
        a.remove(&host);
    }
    approval::revoke(ApprovalKind::WebHost, &host);
}

/// Hook for tier code: does fetching `url` need a user approval?
pub fn needs_approval(url: &str) -> bool {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| !is_allowed_host(h)))
        .unwrap_or(true)
}

#[async_trait::async_trait]
pub trait Resolver: Send + Sync {
    async fn resolve(&self, host: &str, port: u16) -> std::io::Result<Vec<IpAddr>>;
}

pub struct SystemResolver;

#[async_trait::async_trait]
impl Resolver for SystemResolver {
    async fn resolve(&self, host: &str, port: u16) -> std::io::Result<Vec<IpAddr>> {
        Ok(tokio::net::lookup_host((host, port))
            .await?
            .map(|a| a.ip())
            .collect())
    }
}

#[derive(Clone)]
pub struct FetchPolicy {
    pub max_bytes: usize,
    pub max_redirects: usize,
    pub timeout: Duration,
    /// Test seam: connect here instead of the (already checked) address.
    pub connect_override: Option<SocketAddr>,
}

impl Default for FetchPolicy {
    fn default() -> Self {
        Self {
            max_bytes: 2 * 1024 * 1024,
            max_redirects: 5,
            timeout: Duration::from_secs(20),
            connect_override: None,
        }
    }
}

#[derive(Debug)]
pub struct Fetched {
    pub final_url: String,
    pub status: u16,
    pub body: String,
    pub truncated: bool,
}

/// Resolve `url`'s host and refuse if any address is blocked.
async fn checked_addrs(url: &Url, resolver: &dyn Resolver) -> Result<Vec<SocketAddr>> {
    if !matches!(url.scheme(), "http" | "https") {
        bail!("blocked: scheme {} is not http(s)", url.scheme());
    }
    let host = url.host_str().ok_or_else(|| anyhow!("URL has no host"))?;
    let port = url.port_or_known_default().unwrap_or(443);
    let ips = match host
        .trim_matches(|c| c == '[' || c == ']')
        .parse::<IpAddr>()
    {
        Ok(ip) => vec![ip],
        Err(_) => resolver
            .resolve(host, port)
            .await
            .map_err(|e| anyhow!("DNS failure for {host}: {e}"))?,
    };
    if ips.is_empty() {
        bail!("DNS returned no addresses for {host}");
    }
    if let Some(bad) = ips.iter().find(|ip| is_blocked_ip(**ip)) {
        bail!("blocked: {host} resolves to non-public address {bad}");
    }
    Ok(ips
        .into_iter()
        .map(|ip| SocketAddr::new(ip, port))
        .collect())
}

async fn read_capped(mut resp: reqwest::Response, cap: usize) -> Result<(String, bool)> {
    let mut buf: Vec<u8> = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = resp.chunk().await.map_err(|e| anyhow!("Read: {e}"))? {
        if buf.len() + chunk.len() > cap {
            buf.extend_from_slice(&chunk[..cap - buf.len()]);
            truncated = true;
            break;
        }
        buf.extend_from_slice(&chunk);
    }
    Ok((String::from_utf8_lossy(&buf).into_owned(), truncated))
}

/// GET `start` under the SSRF policy. `approver` is asked for each host that
/// is not allowlisted (the initial host and any redirect target host).
pub async fn fetch(
    start: &str,
    policy: &FetchPolicy,
    resolver: &dyn Resolver,
    approver: Option<&dyn ApprovalHook>,
) -> Result<Fetched> {
    let mut url = Url::parse(start).map_err(|e| anyhow!("Invalid URL: {e}"))?;
    for _ in 0..=policy.max_redirects {
        let addrs = checked_addrs(&url, resolver).await?;
        let host = url.host_str().unwrap_or_default().to_string();
        if !is_allowed_host(&host) && !host_approved(&host, &url, approver).await {
            bail!(
                "approval required: host {host} is not on the web allowlist ({})",
                approval::why_denied()
            );
        }
        let pinned = policy.connect_override.map(|a| vec![a]).unwrap_or(addrs);
        let mut b = reqwest::Client::builder()
            .timeout(policy.timeout)
            .user_agent(UA)
            .redirect(reqwest::redirect::Policy::none());
        if host.parse::<IpAddr>().is_err() {
            b = b.resolve_to_addrs(&host, &pinned);
        }
        let resp = b
            .build()?
            .get(url.clone())
            .send()
            .await
            .map_err(|e| anyhow!("Fetch: {}", chain(&e)))?;
        if resp.status().is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok());
            let loc = loc.ok_or_else(|| anyhow!("redirect without Location"))?;
            url = url
                .join(loc)
                .map_err(|e| anyhow!("bad redirect target: {e}"))?;
            continue;
        }
        let status = resp.status().as_u16();
        let (body, truncated) = read_capped(resp, policy.max_bytes).await?;
        return Ok(Fetched {
            final_url: url.to_string(),
            status,
            body,
            truncated,
        });
    }
    bail!("too many redirects")
}

/// `a: b: c` for an error and its sources (reqwest hides the TLS cause).
fn chain(e: &dyn std::error::Error) -> String {
    let mut out = e.to_string();
    let mut cur = e.source();
    while let Some(c) = cur {
        out.push_str(": ");
        out.push_str(&c.to_string());
        cur = c.source();
    }
    out
}

async fn host_approved(host: &str, url: &Url, approver: Option<&dyn ApprovalHook>) -> bool {
    let detail = format!("web fetch to {url}");
    match approver {
        Some(a) => a.approve(ApprovalKind::WebHost, host, &detail).await,
        None => approval::request(ApprovalKind::WebHost, host, &detail).await,
    }
}

#[cfg(test)]
#[path = "safe_fetch_tests.rs"]
mod tests;
