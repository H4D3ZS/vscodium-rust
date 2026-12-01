//! Scope matching: which targets an engagement allows. Exclusions always win.

use super::target::{normalize_name, Cidr, Host, Target};
use std::fmt;
use url::Url;

/// Broadest networks a scope entry may declare (guards against `0.0.0.0/0`).
const MIN_V4_PREFIX: u8 = 8;
const MIN_V6_PREFIX: u8 = 32;

/// One scope-file entry.
pub trait ScopeMatcher: fmt::Debug + Send + Sync {
    /// Inclusion: the whole of `target` lies inside this entry.
    fn covers(&self, target: &Target) -> bool;

    /// Exclusion: any part of `target` falls inside this entry.
    fn overlaps(&self, target: &Target) -> bool {
        self.covers(target)
    }

    /// Whether passive subdomain enumeration of `domain` is in scope.
    fn permits_enumeration(&self, _domain: &str) -> bool {
        false
    }

    /// Whether only some paths on `host` are matched by this entry.
    fn restricts_paths_on(&self, _host: &Host) -> bool {
        false
    }
}

/// `example.com` (exact) or `*.example.com` (subdomains only, not the apex).
#[derive(Debug)]
struct NameMatcher {
    name: String,
    wildcard: bool,
}

impl NameMatcher {
    fn matches(&self, host: &str) -> bool {
        match self.wildcard {
            true => host
                .strip_suffix(&self.name)
                .is_some_and(|p| p.ends_with('.')),
            false => host == self.name,
        }
    }
}

impl ScopeMatcher for NameMatcher {
    fn covers(&self, target: &Target) -> bool {
        matches!(target.host(), Some(Host::Name(host)) if self.matches(host))
    }

    fn permits_enumeration(&self, domain: &str) -> bool {
        self.matches(domain) || (self.wildcard && self.name == domain)
    }
}

#[derive(Debug)]
struct CidrMatcher(Cidr);

impl ScopeMatcher for CidrMatcher {
    fn covers(&self, target: &Target) -> bool {
        target.network().is_some_and(|net| self.0.contains(&net))
    }

    fn overlaps(&self, target: &Target) -> bool {
        target.network().is_some_and(|net| self.0.overlaps(&net))
    }
}

/// A URL entry. Included: same origin, under the path. Excluded: same host,
/// under the path, whatever the scheme or port.
#[derive(Debug)]
struct UrlMatcher {
    host: Host,
    url: Url,
}

impl UrlMatcher {
    fn whole_host(&self) -> bool {
        self.url.path() == "/"
    }
}

fn under(path: &str, prefix: &str) -> bool {
    let prefix = prefix.trim_end_matches('/');
    path.strip_prefix(prefix)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Percent-decoded, lowercased, dot and empty segments resolved.
fn loose_path(path: &str) -> String {
    let decoded = urlencoding::decode_binary(path.as_bytes());
    let decoded = String::from_utf8_lossy(&decoded)
        .to_ascii_lowercase()
        .replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for segment in decoded.split('/') {
        match segment {
            "" | "." => {}
            ".." => drop(parts.pop()),
            other => parts.push(other),
        }
    }
    format!("/{}", parts.join("/"))
}

impl ScopeMatcher for UrlMatcher {
    fn covers(&self, target: &Target) -> bool {
        let Target::Url { host, url } = target else {
            return false;
        };
        let path = url.path().to_ascii_lowercase();
        // An encoded separator or dot may be decoded by the server and escape the prefix.
        let encoded = ["%2f", "%5c", "%2e"].iter().any(|e| path.contains(e));
        *host == self.host
            && url.scheme() == self.url.scheme()
            && url.port_or_known_default() == self.url.port_or_known_default()
            && (self.whole_host() || (!encoded && under(url.path(), self.url.path())))
    }

    fn overlaps(&self, target: &Target) -> bool {
        match target {
            Target::Url { host, url } => {
                *host == self.host && under(&loose_path(url.path()), &loose_path(self.url.path()))
            }
            Target::Host(host) => self.whole_host() && *host == self.host,
            Target::Net(net) => {
                self.whole_host()
                    && matches!(self.host, Host::Ip(ip) if net.contains(&Cidr::single(ip)))
            }
        }
    }

    fn restricts_paths_on(&self, host: &Host) -> bool {
        !self.whole_host() && *host == self.host
    }
}

fn parse_matcher(entry: &str) -> Result<Box<dyn ScopeMatcher>, String> {
    if let Some(suffix) = entry.strip_prefix("*.") {
        let name = normalize_name(suffix).filter(|n| n.contains('.'));
        let name = name.ok_or_else(|| format!("wildcard '{entry}' is invalid or too broad"))?;
        return Ok(Box::new(NameMatcher {
            name,
            wildcard: true,
        }));
    }
    Ok(match Target::parse(entry)? {
        Target::Url { host, url } => Box::new(UrlMatcher { host, url }),
        Target::Net(net) => {
            let min = if net.addr.is_ipv4() {
                MIN_V4_PREFIX
            } else {
                MIN_V6_PREFIX
            };
            if net.prefix < min {
                return Err(format!("network '{entry}' is broader than /{min}"));
            }
            Box::new(CidrMatcher(net))
        }
        Target::Host(Host::Ip(ip)) => Box::new(CidrMatcher(Cidr::single(ip))),
        Target::Host(Host::Name(_)) if entry.contains(':') => {
            return Err(format!("'{entry}': use a URL to scope a single port"));
        }
        Target::Host(Host::Name(name)) => Box::new(NameMatcher {
            name,
            wildcard: false,
        }),
    })
}

fn parse_entries(list: &[String]) -> Result<Vec<Box<dyn ScopeMatcher>>, String> {
    list.iter()
        .map(|entry| parse_matcher(entry.trim()))
        .collect()
}

#[derive(Debug)]
pub struct Scope {
    include: Vec<Box<dyn ScopeMatcher>>,
    exclude: Vec<Box<dyn ScopeMatcher>>,
}

impl Scope {
    pub fn new(in_scope: &[String], out_of_scope: &[String]) -> Result<Scope, String> {
        Ok(Scope {
            include: parse_entries(in_scope)?,
            exclude: parse_entries(out_of_scope)?,
        })
    }

    /// Exclusions win over inclusions.
    pub fn check(&self, raw: &str) -> Result<Target, String> {
        let target = Target::parse(raw)?;
        if self.exclude.iter().any(|m| m.overlaps(&target)) {
            return Err(format!("'{raw}' is explicitly out of scope"));
        }
        if !self.include.iter().any(|m| m.covers(&target)) {
            return Err(format!("'{raw}' does not match any in-scope entry"));
        }
        Ok(target)
    }

    /// For passive enumeration, where `*.example.com` authorizes `example.com`.
    pub fn check_enumeration(&self, raw: &str) -> Result<(), String> {
        let Target::Host(Host::Name(domain)) = Target::parse(raw)? else {
            return Err(format!("'{raw}' is not a domain name"));
        };
        let as_target = Target::Host(Host::Name(domain.clone()));
        if self.exclude.iter().any(|m| m.overlaps(&as_target)) {
            return Err(format!("'{raw}' is explicitly out of scope"));
        }
        let ok = self.include.iter().any(|m| m.permits_enumeration(&domain));
        ok.then_some(())
            .ok_or_else(|| format!("'{raw}' does not match any in-scope domain"))
    }

    /// True when some paths on this host are excluded, so crawlers and fuzzers
    /// (which choose their own paths) must not run against it.
    pub fn has_path_exclusions(&self, host: &Host) -> bool {
        self.exclude.iter().any(|m| m.restricts_paths_on(host))
    }
}
