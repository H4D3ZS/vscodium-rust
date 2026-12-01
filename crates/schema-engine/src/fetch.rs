//! SSRF-safe HTTPS GET with an on-disk cache, for remote `$ref`s and schemastore.
//!
//! Same policy as the IDE engine's `safe_fetch`: TLS always verified, every hop
//! resolved through a resolver that rejects private, loopback, link-local and
//! metadata addresses (so DNS cannot change between check and connect), bounded
//! redirects, bounded body, bounded timeout. Plain `http://` is upgraded to https.

use crate::loader::Loader;
use sha2::{Digest, Sha256};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use ureq::config::Config;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::NextTimeout;
use ureq::Error;

pub const MAX_BODY: u64 = 4 * 1024 * 1024;
pub const MAX_CACHE_FILES: usize = 512;

/// True when the address must never be fetched.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v4_blocked(v),
        IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(m) => v4_blocked(m),
            None => v6_blocked(v),
        },
    }
}

fn v4_blocked(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && (64..128).contains(&o[1]))
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || o[0] >= 240
}

fn v6_blocked(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00
        || (s[0] & 0xffc0) == 0xfe80
        || (s[0] == 0x64 && s[1] == 0xff9b)
}

#[derive(Debug)]
struct GuardedResolver;

impl Resolver for GuardedResolver {
    fn resolve(&self, uri: &ureq::http::Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        let addrs = DefaultResolver::default().resolve(uri, config, timeout)?;
        if addrs.iter().any(|a| is_blocked_ip(a.ip())) {
            return Err(Error::HostNotFound);
        }
        Ok(addrs)
    }
}

fn agent() -> ureq::Agent {
    let config = Config::builder()
        .https_only(true)
        .max_redirects(4)
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(true)
        .build();
    ureq::Agent::with_parts(config, ureq::unversioned::transport::DefaultConnector::default(), GuardedResolver)
}

/// Fetch `url` (https only) with the SSRF guard. Body capped at `max` bytes.
pub fn safe_get(url: &str, max: u64) -> Result<String, String> {
    let url = match url.strip_prefix("http://") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_string(),
    };
    if !url.starts_with("https://") {
        return Err(format!("blocked: {url} is not an https URL"));
    }
    let mut resp = agent().get(&url).header("Accept", "application/json").call().map_err(|e| format!("fetch {url}: {e}"))?;
    resp.body_mut().with_config().limit(max).read_to_string().map_err(|e| format!("read {url}: {e}"))
}

/// File name under the cache directory for `url`.
pub fn cache_file_name(url: &str) -> String {
    let digest = Sha256::digest(url.as_bytes());
    let name: String = digest.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("{name}.json")
}

/// Network + disk-cache loader. `offline` serves only cached entries.
pub struct HttpLoader {
    pub cache_dir: Option<PathBuf>,
    pub ttl: Duration,
    pub offline: bool,
}

impl HttpLoader {
    pub fn new(cache_dir: Option<PathBuf>) -> Self {
        Self { cache_dir, ttl: Duration::from_secs(24 * 3600), offline: false }
    }

    fn path(&self, url: &str) -> Option<PathBuf> {
        Some(self.cache_dir.as_ref()?.join(cache_file_name(url)))
    }

    fn read_cache(&self, url: &str, allow_stale: bool) -> Option<String> {
        let p = self.path(url)?;
        let age = SystemTime::now().duration_since(fs::metadata(&p).ok()?.modified().ok()?).unwrap_or(Duration::MAX);
        (allow_stale || age < self.ttl).then(|| fs::read_to_string(p).ok()).flatten()
    }

    fn write_cache(&self, url: &str, body: &str) {
        let (Some(p), Some(dir)) = (self.path(url), self.cache_dir.as_ref()) else { return };
        if fs::create_dir_all(dir).is_err() {
            return;
        }
        prune(dir);
        let tmp = p.with_extension("tmp");
        if fs::write(&tmp, body).is_ok() {
            let _ = fs::rename(tmp, p);
        }
    }
}

/// Keep the cache directory bounded: drop the oldest entries beyond the cap.
fn prune(dir: &std::path::Path) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut files: Vec<_> = rd.filter_map(Result::ok).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    if files.len() < MAX_CACHE_FILES {
        return;
    }
    files.sort();
    for (_, p) in files.iter().take(files.len() - MAX_CACHE_FILES + 16) {
        let _ = fs::remove_file(p);
    }
}

impl Loader for HttpLoader {
    fn load(&self, uri: &str) -> Result<String, String> {
        if let Some(t) = self.read_cache(uri, self.offline) {
            return Ok(t);
        }
        if self.offline {
            return Err(format!("offline and {uri} is not cached"));
        }
        match safe_get(uri, MAX_BODY) {
            Ok(body) => {
                self.write_cache(uri, &body);
                Ok(body)
            }
            Err(e) => self.read_cache(uri, true).ok_or(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_internal_addresses() {
        for s in ["127.0.0.1", "10.0.0.1", "192.168.0.1", "169.254.169.254", "100.100.100.200", "::1", "fd00::1", "::ffff:127.0.0.1"] {
            assert!(is_blocked_ip(s.parse().unwrap()), "{s}");
        }
        assert!(!is_blocked_ip("93.184.216.34".parse().unwrap()));
    }

    #[test]
    fn refuses_non_https_and_loopback() {
        assert!(safe_get("file:///etc/passwd", 10).is_err());
        assert!(safe_get("https://127.0.0.1/x", 10).is_err());
        assert!(safe_get("http://localhost/x", 10).is_err());
    }

    #[test]
    fn cache_round_trip_and_offline() {
        let dir = tempfile::tempdir().unwrap();
        let l = HttpLoader { cache_dir: Some(dir.path().into()), ttl: Duration::from_secs(60), offline: true };
        assert!(l.load("https://example.invalid/s.json").is_err());
        l.write_cache("https://example.invalid/s.json", "{}");
        assert_eq!(l.load("https://example.invalid/s.json").unwrap(), "{}");
    }
}
