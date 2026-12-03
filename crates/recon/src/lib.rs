//! Pure-Rust recon primitives: passive subdomain enumeration (a native
//! `subfinder`, [`enumerate`]) and active HTTP probing (a native `httpx`,
//! [`probe`]). Enumeration fans out to keyless OSINT sources, each a small
//! [`Source`] with a pure `parse` unit-tested offline; the orchestrators do the
//! HTTP fan-out.
//!
//! Authorization is the caller's responsibility: [`enumerate`] and [`probe`]
//! must only be invoked for targets already cleared by the engagement scope
//! guard (`engine::domain::security::scope`). Output is bounded
//! ([`MAX_SUBDOMAINS`]) and each response body is capped, so a hostile source
//! cannot exhaust memory.

mod dedup;
mod httpx;
mod source;
mod sources;

pub use dedup::normalize;
pub use httpx::{probe, Probe};
pub use source::Source;

use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

/// Hard cap on returned subdomains — bounded output, never an unbounded buffer.
pub const MAX_SUBDOMAINS: usize = 10_000;
/// Per-source HTTP timeout.
const SOURCE_TIMEOUT: Duration = Duration::from_secs(20);
/// Max bytes read from any one response (caps memory per source/probe).
pub(crate) const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
/// Generic client identifier — never leaks operator identity.
pub(crate) const USER_AGENT: &str = "vscodium-rust-recon";

/// The result of a passive enumeration run.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Enumeration {
    pub domain: String,
    /// Unique, normalized, in-domain subdomains, sorted.
    pub subdomains: Vec<String>,
    /// How many in-domain hosts each source contributed.
    pub by_source: BTreeMap<String, usize>,
    /// Sources that failed, with a short reason (the run still succeeds).
    pub errors: BTreeMap<String, String>,
    /// True when the result hit [`MAX_SUBDOMAINS`] and was truncated.
    pub truncated: bool,
}

/// Enumerate subdomains of `domain` across every keyless passive source.
///
/// Performs network I/O. Authorization is the caller's responsibility: only
/// call this for a domain the scope guard has already cleared.
pub async fn enumerate(domain: &str) -> Enumeration {
    let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(SOURCE_TIMEOUT)
        .build()
        .unwrap_or_default();

    let srcs = sources::all();
    let results =
        futures::future::join_all(srcs.iter().map(|s| fetch(&client, s.as_ref(), &domain))).await;

    let mut set: BTreeSet<String> = BTreeSet::new();
    let mut by_source = BTreeMap::new();
    let mut errors = BTreeMap::new();
    for (name, outcome) in results {
        match outcome {
            Ok(hosts) => {
                let kept = dedup::keep_in_domain(hosts, &domain);
                by_source.insert(name.to_string(), kept.len());
                set.extend(kept);
            }
            Err(reason) => {
                errors.insert(name.to_string(), reason);
            }
        }
    }

    let mut subdomains: Vec<String> = set.into_iter().collect();
    let truncated = subdomains.len() > MAX_SUBDOMAINS;
    subdomains.truncate(MAX_SUBDOMAINS);
    Enumeration {
        domain,
        subdomains,
        by_source,
        errors,
        truncated,
    }
}

/// Fetch and parse one source. Never panics; every failure becomes an `Err`
/// string so one dead source cannot sink the whole run.
async fn fetch(
    client: &reqwest::Client,
    source: &dyn Source,
    domain: &str,
) -> (&'static str, Result<Vec<String>, String>) {
    let name = source.name();
    let url = source.request_url(domain);
    let outcome = async {
        let mut req = client.get(&url);
        if let Some(accept) = source.accept() {
            req = req.header(reqwest::header::ACCEPT, accept);
        }
        let resp = req.send().await.map_err(|e| short(&e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("HTTP {}", status.as_u16()));
        }
        let body = resp.bytes().await.map_err(|e| short(&e.to_string()))?;
        let capped = &body[..body.len().min(MAX_BODY_BYTES)];
        Ok(source.parse(&String::from_utf8_lossy(capped)))
    }
    .await;
    (name, outcome)
}

/// Keep error strings short and free of the full URL.
pub(crate) fn short(s: &str) -> String {
    s.chars().take(160).collect()
}
