//! Probes judged by reflection or response differences: XSS markers, URL and
//! header injection, XML/XPath, format strings, integer boundaries.

use super::text::clip;
use super::{uri_path, Finding, FnInj, InjectionRule, Probe, Session};

type StartFn = fn(&mut Session) -> Vec<Probe>;
type OnFn = fn(&mut Session, u32) -> Vec<Probe>;

pub fn register(v: &mut Vec<Box<dyn InjectionRule>>) {
    let rules: [(&'static str, &'static str, bool, StartFn, OnFn); 7] = [
        (
            "xss-injection",
            "XSS Injection checks",
            true,
            xss_start,
            xss_on,
        ),
        (
            "url-injection",
            "URL Injection checks",
            true,
            url_start,
            url_on,
        ),
        (
            "header-inject",
            "HTTP Header Injection checks",
            true,
            hdr_start,
            hdr_on,
        ),
        (
            "xml-injection",
            "XML Injection checks",
            true,
            xml_start,
            xml_on,
        ),
        (
            "xpath-injection",
            "Blind XPath Injection Checks",
            false,
            xpath_start,
            xpath_on,
        ),
        (
            "format-string-inject",
            "Format String Injection Checks",
            false,
            fmt_start,
            fmt_on,
        ),
        (
            "integer-overflow-inject",
            "Integer Overflow Injection Checks",
            false,
            int_start,
            int_on,
        ),
    ];
    for (id, name, enabled, start, on) in rules {
        v.push(Box::new(FnInj {
            id,
            name,
            enabled,
            start,
            on,
        }));
    }
}

fn skip(s: &mut Session, idx: u32) -> bool {
    if s.failed() {
        return true;
    }
    if s.res(idx).fetch_fail {
        s.set_failed();
        return true;
    }
    false
}

/// One altered request per payload, slot = position, value replaced (not appended).
fn replace_all(s: &Session, payloads: &[&str]) -> Vec<Probe> {
    if !s.is_parametric() {
        return Vec::new();
    }
    payloads
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            s.altered(p, false).map(|req| Probe {
                index: i as u32,
                req,
            })
        })
        .collect()
}

/// Reflected-marker check: any response echoing a `vega-xss-` tag is an XSS lead.
fn content_checks(s: &mut Session, idx: u32) {
    let (req, res) = (s.req(idx).clone(), s.res(idx).clone());
    if res.body.contains("vega-xss-") {
        let f = Finding::new(
            "vinfo-xss",
            &req.uri,
            format!("xss:{}", req.uri),
            clip(&res.body, 200),
        );
        s.alert(f.detection("Reflected Cross-Site Scripting"));
    }
}

/// Alert once per module run for message-style findings.
fn alert_once(s: &mut Session, kind: &str, req_idx: u32, tag: &str, msg: &str) {
    let p = uri_path(&s.req(req_idx).uri);
    let key = format!("{kind}:{p}:{}:{tag}", s.param_name());
    if !s.alert_exists(&key) {
        s.alert(Finding::new(kind, &p, key, msg.to_string()));
    }
}

// ---- XSS --------------------------------------------------------------------

const XSS: [&str; 16] = [
    "",
    ".htaccess.aspx",
    "</textarea>",
    "\" src=",
    " src=",
    "\n ",
    "*/ ",
    "' ",
    "javascript:",
    "vbscript:",
    "\" onMouseOver=",
    "\" style=",
    "' onMouseOver=",
    "' style=",
    "\" ",
    "' ",
];

fn xss_start(s: &mut Session) -> Vec<Probe> {
    if !s.is_parametric() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (i, payload) in XSS.iter().enumerate() {
        let xid = s.next_xss_id();
        let tag = if i == 0 {
            format!("vega-xss-{xid}")
        } else {
            format!("vega-xss-{xid}-{payload}")
        };
        let mut req = s.altered_js(&tag, true);
        if i == 0 {
            req.add_header("Referer", &tag);
        }
        out.push(Probe {
            index: i as u32,
            req,
        });
    }
    out
}

fn xss_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    content_checks(s, idx);
    Vec::new()
}

// ---- URL injection ------------------------------------------------------------

const URLS: [&str; 5] = [
    "http://vega.invalid/;?",
    "//vega.invalid/;?",
    "vega://invalid/;?",
    " src=http://vega.invalid/;?",
    "\" src=http://vega.invalid/;?",
];

fn url_start(s: &mut Session) -> Vec<Probe> {
    replace_all(s, &URLS)
}

fn injected_url(v: &str) -> bool {
    v.starts_with("http://vega.invalid") || v.starts_with("//vega.invalid/")
}

fn refresh_injected(refresh: &str) -> bool {
    let parts: Vec<&str> = refresh.split('=').collect();
    if parts.len() < 2 {
        return false;
    }
    let mut val = parts[1];
    let quoted = val.starts_with('"') || val.starts_with('\'');
    if quoted {
        val = &val[1..];
    }
    injected_url(val) || val.starts_with("vega://") || (quoted && val.contains(';'))
}

fn url_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    let res = s.res(idx).clone();
    if res
        .first_header("Location")
        .is_some_and(|(_, v)| injected_url(&v))
    {
        alert_once(
            s,
            "vinfo-url-inject",
            idx,
            "location",
            "Injected URL in Location header",
        );
    }
    if res
        .first_header("Refresh")
        .is_some_and(|(_, v)| refresh_injected(&v))
    {
        alert_once(
            s,
            "vinfo-url-inject",
            idx,
            "refresh",
            "Injected URL in Refresh header",
        );
    }
    content_checks(s, idx);
    Vec::new()
}

// ---- header injection -----------------------------------------------------------

fn hdr_start(s: &mut Session) -> Vec<Probe> {
    ["bogus\nVega-Inject:bogus", "bogus\rVega-Inject:bogus"]
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            s.altered(p, true).map(|req| Probe {
                index: i as u32,
                req,
            })
        })
        .collect()
}

fn hdr_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    if s.res(idx).has_header("Vega-Inject") {
        alert_once(
            s,
            "vinfo-header-inject",
            idx,
            "",
            "Injected Vega-Inject header into response",
        );
    }
    Vec::new()
}

// ---- XML ----------------------------------------------------------------------------

fn xml_start(s: &mut Session) -> Vec<Probe> {
    replace_all(s, &["vega>'>\"><vega></vega>", "vega>'>\"></vega><vega>"])
}

fn xml_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    if skip(s, idx) || s.incr_count() < 2 {
        return Vec::new();
    }
    if !s.fp_match(0, 1) {
        alert_once(
            s,
            "vinfo-xml-inject",
            0,
            "",
            "responses for <vega></vega> and </vega><vega> look different",
        );
        s.response_check(1);
    }
    Vec::new()
}

// ---- XPath ----------------------------------------------------------------------------

const XPATH: [(&str, &str); 5] = [
    ("e'", "Test"),
    ("e' or 1 eq 1 or 'a' = 'a", "XPath 2.0"),
    ("e\" or 1 eq 1 or \"a\" = \"a", "XPath 2.0"),
    ("e' or true() or 'a'='a", "XPath"),
    ("e\" or true() or \"a\"=\"a", "XPath"),
];

fn xpath_probe(s: &Session, i: usize) -> Vec<Probe> {
    s.altered(XPATH[i].0, false)
        .map(|req| Probe {
            index: i as u32,
            req,
        })
        .into_iter()
        .collect()
}

fn xpath_start(s: &mut Session) -> Vec<Probe> {
    if !s.is_parametric() {
        return Vec::new();
    }
    let mut v = xpath_probe(s, 0);
    v.extend(xpath_probe(s, 1));
    v
}

fn xpath_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    if skip(s, idx) {
        return Vec::new();
    }
    if s.incr_count() < 2 || idx < 1 {
        return Vec::new();
    }
    if !s.fp_match(idx as i64, 0) {
        let p = uri_path(&s.req(idx).uri);
        let key = format!("vinfo-differential-xpath:{p}:{}", s.param_name());
        let out = s.res(idx).body.clone();
        let det = format!(
            "{} Blind Injection Differential Checks",
            XPATH[idx as usize].1
        );
        s.alert(Finding::new("vinfo-differential-xpath", &p, key, out).detection(&det));
        return Vec::new();
    }
    if (idx as usize) + 1 < XPATH.len() {
        return xpath_probe(s, idx as usize + 1);
    }
    Vec::new()
}

// ---- format string ------------------------------------------------------------------------

fn fmt_start(s: &mut Session) -> Vec<Probe> {
    replace_all(
        s,
        &[
            "vega%dn%dn%dn%dn%dn%dn%dn%dn",
            "vega%nd%nd%nd%nd%nd%nd%nd%nd",
        ],
    )
}

fn fmt_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    if skip(s, idx) || s.incr_count() < 2 {
        return Vec::new();
    }
    if !s.fp_match(0, 1) {
        alert_once(
            s,
            "vinfo-format-string",
            1,
            "",
            "Response to %dn%dn%dn... different than to %nd%nd%nd...",
        );
        s.response_check(1);
    }
    Vec::new()
}

// ---- integer overflow --------------------------------------------------------------------------

const INTS: [&str; 9] = [
    "-0000012345",
    "-2147483649",
    "-2147483648",
    "0000012345",
    "2147483647",
    "2147483648",
    "4294967295",
    "4294967296",
    "0000023456",
];

fn int_start(s: &mut Session) -> Vec<Probe> {
    replace_all_unchecked(s, &INTS)
}

/// Like `replace_all` but without the parametric gate (the original had none).
fn replace_all_unchecked(s: &Session, payloads: &[&str]) -> Vec<Probe> {
    payloads
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            s.altered(p, false).map(|req| Probe {
                index: i as u32,
                req,
            })
        })
        .collect()
}

fn int_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    if skip(s, idx) || s.incr_count() < 9 || !s.fp_match(3, 8) {
        return Vec::new();
    }
    let cases: [(i64, u32, &str); 6] = [
        (0, 1, "Response to -(2^31-1) different than to -12345"),
        (0, 2, "Response to -2^31 different than to -12345"),
        (3, 4, "Response to 2^31-1 different than to 12345"),
        (3, 5, "Response to 2^31 different than to 12345"),
        (3, 6, "Response to 2^32-1 different than to 12345"),
        (3, 7, "Response to 2^32 different than to 12345"),
    ];
    for (base, i, msg) in cases {
        if !s.fp_match(base, i as i64) {
            alert_once(s, "vinfo-integer-overflow", i, &i.to_string(), msg);
            s.response_check(i);
        }
    }
    Vec::new()
}
