//! Best-effort `format` checks. Unknown formats pass; violations are warnings.

use std::net::{Ipv4Addr, Ipv6Addr};

/// Returns a message when `s` violates `format`.
pub fn check(format: &str, s: &str) -> Option<String> {
    let ok = match format {
        "date" => date(s),
        "time" => time(s),
        "date-time" => s.split_once(['T', 't']).is_some_and(|(d, t)| date(d) && time(t)),
        "email" | "idn-email" => email(s),
        "ipv4" => s.parse::<Ipv4Addr>().is_ok(),
        "ipv6" => s.parse::<Ipv6Addr>().is_ok(),
        "uri" => url::Url::parse(s).is_ok(),
        "uri-reference" | "iri-reference" => !s.contains(' '),
        "hostname" => hostname(s),
        "uuid" => uuid(s),
        "regex" => fancy_regex::Regex::new(s).is_ok(),
        "color-hex" => s.strip_prefix('#').is_some_and(|h| matches!(h.len(), 3 | 4 | 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit())),
        _ => true,
    };
    (!ok).then(|| format!("String is not a valid {}.", label(format)))
}

fn label(f: &str) -> &str {
    match f {
        "ipv4" => "IPv4 address",
        "ipv6" => "IPv6 address",
        "uri" | "uri-reference" => "URI",
        other => other,
    }
}

fn num(s: &str, len: usize) -> Option<u32> {
    (s.len() == len && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok()).flatten()
}

fn date(s: &str) -> bool {
    let p: Vec<&str> = s.split('-').collect();
    let [y, m, d] = p.as_slice() else { return false };
    let (Some(y), Some(m), Some(d)) = (num(y, 4), num(m, 2), num(d, 2)) else { return false };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let max = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u32::from(leap),
        _ => return false,
    };
    (1..=max).contains(&d)
}

fn time(s: &str) -> bool {
    let body = s.trim_end_matches(['Z', 'z']);
    let (clock, zone_ok) = if body.len() != s.len() {
        (body, true)
    } else {
        match s.rfind(['+', '-']) {
            Some(i) => (&s[..i], s[i + 1..].split_once(':').is_some_and(|(h, m)| num(h, 2).is_some_and(|h| h < 24) && num(m, 2).is_some_and(|m| m < 60))),
            None => (s, false),
        }
    };
    let clock = clock.split_once('.').map_or(clock, |(c, frac)| if frac.bytes().all(|b| b.is_ascii_digit()) { c } else { "" });
    let p: Vec<&str> = clock.split(':').collect();
    let [h, m, sec] = p.as_slice() else { return false };
    zone_ok && matches!((num(h, 2), num(m, 2), num(sec, 2)), (Some(h), Some(m), Some(s)) if h < 24 && m < 60 && s <= 60)
}

fn email(s: &str) -> bool {
    match s.rsplit_once('@') {
        Some((l, d)) => !l.is_empty() && !d.is_empty() && !s.contains(' ') && (hostname(d) || d.starts_with('[')),
        None => false,
    }
}

fn hostname(s: &str) -> bool {
    let s = s.strip_suffix('.').unwrap_or(s);
    !s.is_empty()
        && s.len() <= 253
        && s.split('.').all(|l| {
            !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn uuid(s: &str) -> bool {
    let p: Vec<&str> = s.split('-').collect();
    p.len() == 5 && [8, 4, 4, 4, 12].iter().zip(&p).all(|(n, x)| x.len() == *n && x.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::check;

    #[test]
    fn formats() {
        assert!(check("date", "2024-02-29").is_none());
        assert!(check("date", "2023-02-29").is_some());
        assert!(check("date-time", "2024-01-01T10:00:00Z").is_none());
        assert!(check("email", "a@b.co").is_none());
        assert!(check("ipv4", "1.2.3").is_some());
        assert!(check("unknown-format", "x").is_none());
    }
}
