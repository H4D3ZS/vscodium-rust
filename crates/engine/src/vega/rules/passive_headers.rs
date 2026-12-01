//! Passive rules over response headers: CORS/XSS-filter, framing, character sets.

use super::{uri_path, Finding, FnRule, ResponseRule};
use crate::vega::model::{HttpRequest, HttpResponse};

pub fn register(v: &mut Vec<Box<dyn ResponseRule>>) {
    let rules: [(
        &'static str,
        &'static str,
        fn(&HttpRequest, &HttpResponse, &mut Vec<Finding>),
    ); 4] = [
        ("vinfo-headers", "HTTP Header Checks", headers),
        (
            "vinfo-xframeoptions",
            "X-Frame-Options Header Not Set",
            xframe,
        ),
        (
            "vinfo-missing-charset",
            "Character Set Not Specified",
            missing_charset,
        ),
        (
            "vinfo-unsafe-charset",
            "Unsafe Or Unrecognized Character Set",
            unsafe_charset,
        ),
    ];
    for (id, name, f) in rules {
        v.push(Box::new(FnRule { id, name, f }));
    }
}

fn headers(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let p = uri_path(&req.uri);
    if let Some((n, v)) = res
        .first_header("X-XSS-Protection")
        .filter(|(_, v)| v == "0")
    {
        let key = format!("vinfo-xss-filter-disabled{p}");
        out.push(Finding::new(
            "vinfo-xss-filter-disabled",
            &p,
            key,
            format!("{n}: {v}"),
        ));
    }
    if let Some((n, v)) = res
        .first_header("Access-Control-Allow-Origin")
        .filter(|(_, v)| v == "*")
    {
        let key = format!("vinfo-insecure-cors-ac{p}");
        out.push(Finding::new(
            "vinfo-insecure-cors-ac",
            &p,
            key,
            format!("{n}: {v}"),
        ));
    }
}

/// Fraction of leading characters that are plain ASCII text.
fn mostly_ascii(body: &str) -> bool {
    let (mut total, mut ascii) = (0usize, 0usize);
    for c in body.chars().take(1024) {
        total += 1;
        if c.is_ascii() {
            ascii += 1;
        }
    }
    total > 0 && ascii * 100 >= total * 95
}

fn xframe(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    if res.body.is_empty() || !mostly_ascii(&res.body) {
        return;
    }
    let ok = re!(r"(?i)(DENY|SAMEORIGIN)|(ALLOW-FROM\s*:\s*.+)");
    let bad = match res.first_header("X-Frame-Options") {
        Some((_, v)) => !ok.is_match(&v),
        None => true,
    };
    if bad {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vinfo-xframeoptions",
            &p,
            format!("vinfo-xframe-options{p}"),
            req.uri.clone(),
        ));
    }
}

fn missing_charset(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let Some((_, ct)) = res.first_header("Content-Type") else {
        return;
    };
    let sub = re!(r"^text/(\w+)")
        .captures(&ct)
        .map(|c| c[1].to_lowercase());
    if sub.is_none() || sub.as_deref() == Some("css") || res.body.is_empty() {
        return;
    }
    let in_header = re!(r".+charset\s?=.+").is_match(&ct);
    let in_body = re!(r"(?im)<meta.+charset\s?=[^<>]+>").is_match(&res.body);
    if !in_header && !in_body {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vinfo-missing-charset",
            &p,
            format!("vinfo-missing-charset:{p}"),
            req.uri.clone(),
        ));
    }
}

const SAFE_CHARSETS: [&str; 13] = [
    "utf-8",
    "iso-8859-1",
    "iso-8859-2",
    "iso8859-1",
    "iso8859-2",
    "iso8859-15",
    "iso8859-16",
    "iso-8859-15",
    "iso-8859-16",
    "windows-1252",
    "windows-1250",
    "us-ascii",
    "koi8-r",
];

fn unsafe_charset(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let Some((name, ct)) = res.first_header("Content-Type") else {
        return;
    };
    if res.body.is_empty() {
        return;
    }
    let p = uri_path(&req.uri);
    let head = re!(r#"(?i)^text/\w+;.+charset\s*=['"]?([^'";]+)['"]?"#);
    if let Some(c) = head
        .captures(&ct)
        .filter(|c| !SAFE_CHARSETS.contains(&c[1].to_lowercase().as_str()))
    {
        let _ = c;
        let key = format!("vinfo-unsafe-charset-header:{p}");
        out.push(Finding::new(
            "vinfo-unsafe-charset-header",
            &p,
            key,
            format!("{name}: {ct}"),
        ));
    }
    let body = re!(r#"(?im)<meta.+charset\s*=['"]?([^'"]+)['"]?.*>"#);
    if let Some(c) = body
        .captures(&res.body)
        .filter(|c| !SAFE_CHARSETS.contains(&c[1].to_lowercase().as_str()))
    {
        let key = format!("vinfo-unsafe-charset-body:{p}");
        out.push(Finding::new(
            "vinfo-unsafe-charset-body",
            &p,
            key,
            c[0].to_string(),
        ));
    }
}
