//! Passive HTML checks: script includes, AJAX code, comments, meta tags.

use super::text::{clip, elements, enclosed_with_keyword, is_https, scheme_host};
use super::{uri_path, Finding, FnRule, ResponseRule};
use crate::vega::model::{HttpRequest, HttpResponse};

pub fn register(v: &mut Vec<Box<dyn ResponseRule>>) {
    let rules: [(
        &'static str,
        &'static str,
        fn(&HttpRequest, &HttpResponse, &mut Vec<Finding>),
    ); 4] = [
        (
            "insecure-script-include",
            "Insecure Script Include",
            script_include,
        ),
        ("vinfo-ajax", "AJAX Detector", ajax),
        (
            "vinfo-comments",
            "HTML Interesting Comments Detection",
            comments,
        ),
        ("vinfo-metatags", "Interesting Meta Tag Detection", metatags),
    ];
    for (id, name, f) in rules {
        v.push(Box::new(FnRule { id, name, f }));
    }
}

/// Syntactically plausible public host name (two or more labels, non-numeric TLD).
fn valid_domain(h: &str) -> bool {
    let labels: Vec<&str> = h.split('.').collect();
    labels.len() >= 2
        && labels
            .iter()
            .all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        && !labels[labels.len() - 1].chars().all(|c| c.is_ascii_digit())
}

/// Approximate registrable domain (no public-suffix list): last two labels, or
/// three when the second-level label is a common generic one under a ccTLD.
fn registrable(h: &str) -> String {
    let l: Vec<&str> = h.split('.').collect();
    let n = l.len();
    let generic = [
        "co", "com", "org", "net", "gov", "edu", "ac", "or", "ne", "go",
    ];
    let take = if n >= 3 && l[n - 1].len() == 2 && generic.contains(&l[n - 2]) {
        3
    } else {
        2
    };
    l[n.saturating_sub(take)..].join(".")
}

fn script_include(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let (_, host) = scheme_host(&req.uri);
    let https = is_https(req);
    let p = uri_path(&req.uri);
    for tag in elements(&res.body, "script") {
        let Some(src) = tag.attr("src").map(str::to_lowercase) else {
            continue;
        };
        let remote = src.starts_with("http://") || src.starts_with("https://");
        if remote {
            let (_, shost) = scheme_host(&src);
            let cross = if valid_domain(&shost) && valid_domain(&host) {
                registrable(&shost) != registrable(&host)
            } else {
                shost != host
            };
            if cross {
                let key = format!("xs-script-include:{p}:{src}");
                let o = format!("Local domain: {host}\nScript source: {src}");
                out.push(Finding::new("xs-script-include", &p, key, o));
            }
        }
        if https && src.starts_with("http://") {
            let key = format!("insecure-script-include:{p}:{src}");
            out.push(Finding::new(
                "insecure-script-include",
                &p,
                key,
                format!("Script source: {src}"),
            ));
        }
    }
}

fn ajax(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    let marker =
        re!(r"(?i)(eval\(|microsoft\.xmlhttp|activexobject|msxml2\.xmlhttp|xmlhttprequest)");
    let hit = elements(&res.body, "script")
        .into_iter()
        .filter(|t| marker.is_match(&t.inner))
        .last();
    if let Some(t) = hit {
        let p = uri_path(&req.uri);
        let o = if t.inner.chars().count() > 200 {
            format!("{}...", clip(&t.inner, 199))
        } else {
            t.inner
        };
        out.push(Finding::new("vinfo-ajax", &p, format!("vinfo-ajax:{p}"), o));
    }
}

fn collect(body: &str, open: &str, close: &str, words: &[&str]) -> String {
    let mut out = String::new();
    for w in words {
        if let Some(m) = enclosed_with_keyword(body, open, close, w) {
            out.push_str(&m);
            out.push('\n');
        }
    }
    out
}

fn comments(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    const WORDS: [&str; 15] = [
        "user", "pass", "bug", "fix", "hack", "caution", "account", "bypass", "login", "todo",
        "warning", "note", "admin", "backdoor", "config",
    ];
    let o = collect(&res.body, "<!--", "-->", &WORDS);
    if !o.is_empty() {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vinfo-comments",
            &p,
            format!("vinfo-comments{p}{o}"),
            o,
        ));
    }
}

fn metatags(req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
    const WORDS: [&str; 9] = [
        "user",
        "password",
        "source",
        "author",
        "microsoft",
        "visual",
        "linux",
        "release",
        "version",
    ];
    let o = collect(&res.body, "<meta", ">", &WORDS);
    if !o.is_empty() {
        let p = uri_path(&req.uri);
        out.push(Finding::new(
            "vinfo-metatags",
            &p,
            format!("vinfo-metatags{p}{o}"),
            o,
        ));
    }
}
