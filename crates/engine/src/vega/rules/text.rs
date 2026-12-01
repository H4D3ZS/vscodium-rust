//! Small text helpers shared by the rules (URL parts, HTML scanning, checksums).

use crate::vega::model::HttpRequest;

/// `(scheme, lowercase host)` of the request URL, empty strings when unparsable.
pub fn scheme_host(uri: &str) -> (String, String) {
    match url::Url::parse(uri) {
        Ok(u) => (
            u.scheme().to_string(),
            u.host_str().unwrap_or("").to_lowercase(),
        ),
        Err(_) => (String::new(), String::new()),
    }
}

pub fn is_https(req: &HttpRequest) -> bool {
    scheme_host(&req.uri).0 == "https"
}

/// Luhn checksum over the digits of `s` (false when there are none).
pub fn luhn(s: &str) -> bool {
    let digits: Vec<u32> = s.chars().filter_map(|c| c.to_digit(10)).rev().collect();
    if digits.is_empty() {
        return false;
    }
    let total: u32 = digits
        .iter()
        .enumerate()
        .map(|(i, &d)| {
            if i % 2 == 1 {
                2 * d - if d > 4 { 9 } else { 0 }
            } else {
                d
            }
        })
        .sum();
    total % 10 == 0
}

/// A parsed HTML element: lowercase attribute names, raw inner text.
pub struct Tag {
    pub attrs: Vec<(String, String)>,
    pub inner: String,
}

impl Tag {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

fn parse_attrs(s: &str) -> Vec<(String, String)> {
    let re = re!(r#"([A-Za-z_:][-A-Za-z0-9_:.]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?"#);
    re.captures_iter(s)
        .map(|c| {
            let v = (2..=4).find_map(|i| c.get(i)).map_or("", |m| m.as_str());
            (c[1].to_lowercase(), v.to_string())
        })
        .collect()
}

/// Every `<name ...>inner</name>` element (inner empty for unclosed void tags).
pub fn elements(html: &str, name: &str) -> Vec<Tag> {
    let pat = format!(
        r"(?is)<{n}\b([^>]*)>(?:(.*?)</{n}\s*>)?",
        n = regex::escape(name)
    );
    let Ok(re) = regex::Regex::new(&pat) else {
        return Vec::new();
    };
    re.captures_iter(html)
        .map(|c| Tag {
            attrs: parse_attrs(c.get(1).map_or("", |m| m.as_str())),
            inner: c.get(2).map_or("", |m| m.as_str()).to_string(),
        })
        .collect()
}

/// `<form>` bodies: each runs to its `</form>` or to the next `<form`, whichever comes first.
pub fn forms(html: &str) -> Vec<Tag> {
    let lower = html.to_ascii_lowercase();
    let starts: Vec<usize> = lower.match_indices("<form").map(|(i, _)| i).collect();
    let mut out = Vec::new();
    for (n, &s) in starts.iter().enumerate() {
        let next = starts.get(n + 1).copied().unwrap_or(html.len());
        let end = lower[s..]
            .find("</form")
            .map_or(next, |e| (s + e).min(next));
        let head_end = html[s..end].find('>').map_or(end, |h| s + h);
        out.push(Tag {
            attrs: parse_attrs(&html[s + 5..head_end]),
            inner: html[(head_end + 1).min(end)..end].to_string(),
        });
    }
    out
}

/// First span that starts with `open`, ends at the next `close`, and mentions
/// `kw` (ASCII case-insensitive) before that close.
pub fn enclosed_with_keyword(text: &str, open: &str, close: &str, kw: &str) -> Option<String> {
    let low = text.to_ascii_lowercase();
    let (open, close, kw) = (
        open.to_ascii_lowercase(),
        close.to_ascii_lowercase(),
        kw.to_ascii_lowercase(),
    );
    for (p, _) in low.match_indices(&open) {
        let from = p + open.len();
        let Some(q) = low[from..].find(&close) else {
            return None;
        };
        if low[from..from + q].contains(&kw) {
            return Some(text[p..from + q + close.len()].to_string());
        }
    }
    None
}

/// First `open` ... `close` span with at least one character in between,
/// ending at the first `close` after the opener.
pub fn delimited(text: &str, open: &str, close: &str) -> Option<String> {
    for (p, _) in text.match_indices(open) {
        let from = p + open.len();
        if let Some(q) = text[from..].find(close) {
            if q > 0 {
                return Some(text[p..from + q + close.len()].to_string());
            }
        }
    }
    None
}

/// Truncate to `n` chars (used for evidence strings).
pub fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
