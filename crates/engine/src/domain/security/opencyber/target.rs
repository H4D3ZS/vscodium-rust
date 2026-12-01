//! Parsing of one target string. Everything here fails closed: a string that
//! cannot be read as exactly one host, network or http(s) URL is refused.

use std::net::IpAddr;
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Host {
    Name(String),
    Ip(IpAddr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    pub(super) addr: IpAddr,
    pub(super) prefix: u8,
}

impl Cidr {
    pub fn parse(s: &str) -> Option<Cidr> {
        let (addr, prefix) = s.split_once('/')?;
        let addr: IpAddr = addr.parse().ok()?;
        let prefix: u8 = prefix.parse().ok()?;
        (prefix <= width(addr)).then_some(Cidr { addr, prefix })
    }

    pub(super) fn single(addr: IpAddr) -> Cidr {
        Cidr {
            addr,
            prefix: width(addr),
        }
    }

    pub(super) fn contains(&self, other: &Cidr) -> bool {
        if width(self.addr) != width(other.addr) || other.prefix < self.prefix {
            return false;
        }
        let shift = u32::from(width(self.addr) - self.prefix);
        let net = |ip| bits(ip).checked_shr(shift).unwrap_or(0);
        net(self.addr) == net(other.addr)
    }

    pub(super) fn overlaps(&self, other: &Cidr) -> bool {
        self.contains(other) || other.contains(self)
    }
}

fn width(ip: IpAddr) -> u8 {
    if ip.is_ipv4() {
        32
    } else {
        128
    }
}

fn bits(ip: IpAddr) -> u128 {
    match ip {
        IpAddr::V4(v4) => u128::from(u32::from(v4)),
        IpAddr::V6(v6) => u128::from(v6),
    }
}

#[derive(Clone, Debug)]
pub enum Target {
    Host(Host),
    Net(Cidr),
    Url { host: Host, url: Url },
}

impl Target {
    /// Accepts `http(s)://…`, an IP, a CIDR, `host` or `host:port`.
    pub fn parse(raw: &str) -> Result<Target, String> {
        let bad = |why: &str| Err(format!("'{raw}' is not a checkable target: {why}"));
        if raw.is_empty() || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return bad("empty, or contains whitespace/control characters");
        }
        if !raw.is_ascii() || raw.contains('\\') || raw.starts_with(['-', '@']) {
            return bad("non-ASCII, backslash, or leading '-'/'@'");
        }
        if raw.contains("://") {
            return parse_url(raw);
        }
        if let Ok(ip) = raw.parse::<IpAddr>() {
            return Ok(Target::Host(Host::Ip(ip.to_canonical())));
        }
        if raw.contains('/') {
            return match Cidr::parse(raw) {
                Some(net) => Ok(Target::Net(net)),
                None => bad("only CIDRs may contain '/' without http(s)://"),
            };
        }
        parse_host_port(raw)
            .map(Target::Host)
            .map_or_else(|| bad("invalid host"), Ok)
    }

    pub fn host(&self) -> Option<&Host> {
        match self {
            Target::Host(host) | Target::Url { host, .. } => Some(host),
            Target::Net(_) => None,
        }
    }

    pub(super) fn network(&self) -> Option<Cidr> {
        match (self, self.host()) {
            (Target::Net(net), _) => Some(*net),
            (_, Some(Host::Ip(ip))) => Some(Cidr::single(*ip)),
            _ => None,
        }
    }
}

fn parse_url(raw: &str) -> Result<Target, String> {
    let bad = |why: &str| Err(format!("'{raw}' is not a checkable URL: {why}"));
    let rest = raw.split_once("://").map_or("", |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Forms that different HTTP clients resolve to different hosts.
    if authority.is_empty() || authority.contains(['@', '%', '{', '}']) {
        return bad("empty or ambiguous authority");
    }
    let Ok(url) = Url::parse(raw) else {
        return bad("unparseable");
    };
    if !matches!(url.scheme(), "http" | "https") {
        return bad("only http and https are allowed");
    }
    let host = match url.host() {
        Some(url::Host::Ipv4(ip)) => Some(Host::Ip(IpAddr::V4(ip))),
        Some(url::Host::Ipv6(ip)) => Some(Host::Ip(IpAddr::V6(ip).to_canonical())),
        Some(url::Host::Domain(name)) => normalize_name(name).map(Host::Name),
        None => None,
    };
    match host {
        Some(host) => Ok(Target::Url { host, url }),
        None => bad("invalid host"),
    }
}

fn parse_host_port(raw: &str) -> Option<Host> {
    let (host, port) = match raw.strip_prefix('[') {
        Some(v6) => {
            let (ip, after) = v6.split_once(']')?;
            let port = if after.is_empty() {
                None
            } else {
                Some(after.strip_prefix(':')?)
            };
            return port.is_none_or(|p| p.parse::<u16>().is_ok()).then(|| {
                ip.parse::<IpAddr>()
                    .ok()
                    .map(|ip| Host::Ip(ip.to_canonical()))
            })?;
        }
        None => match raw.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (raw, None),
        },
    };
    if port.is_some_and(|p| p.parse::<u16>().is_err()) {
        return None;
    }
    match host.parse::<IpAddr>() {
        Ok(ip) => Some(Host::Ip(ip.to_canonical())),
        Err(_) => normalize_name(host).map(Host::Name),
    }
}

/// Lowercased DNS name. The last label must start with a letter, which refuses
/// octet ranges (`10.0.0.1-9`) and integer/hex spellings of IP addresses.
pub(super) fn normalize_name(name: &str) -> Option<String> {
    let name = name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase();
    let label_ok = |l: &str| {
        !l.is_empty()
            && l.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    let tld_ok = name
        .rsplit('.')
        .next()?
        .starts_with(|c: char| c.is_ascii_alphabetic());
    (tld_ok && name.split('.').all(label_ok)).then_some(name)
}
