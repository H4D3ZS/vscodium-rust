//! Path-level probes that do not fuzz a parameter: HTTP TRACE and the
//! cross-domain policy file audit.

use super::{Finding, FnInj, InjectionRule, Probe, Session};

pub fn register(v: &mut Vec<Box<dyn InjectionRule>>) {
    v.push(Box::new(FnInj {
        id: "http-trace",
        name: "HTTP Trace Probes",
        enabled: true,
        start: trace_start,
        on: trace_on,
    }));
    v.push(Box::new(FnInj {
        id: "cross-domain-policy-audit",
        name: "Cross Domain Policy Auditor",
        enabled: true,
        start: policy_start,
        on: policy_on,
    }));
}

const TRACE_KEY: &str = "vinfo-http-trace:";

fn trace_start(s: &mut Session) -> Vec<Probe> {
    if s.is_parametric() || s.alert_exists(TRACE_KEY) {
        return Vec::new();
    }
    let mut req = s.raw_request("TRACE", None, Some(&s.full_path()));
    req.add_header("SQUEEM1SH", "OSS1FR4GE");
    vec![Probe { index: 0, req }]
}

fn trace_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    let res = s.res(idx).clone();
    if res.body.contains("TRACE") && res.body.contains("OSS1FR4GE") {
        let server = res.first_header("Server").map(|h| h.1).unwrap_or_default();
        let f = Finding::new(
            "vinfo-http-trace",
            &server,
            format!("{TRACE_KEY}{server}"),
            res.body,
        );
        s.alert(f);
    }
    Vec::new()
}

fn policy_start(s: &mut Session) -> Vec<Probe> {
    let root = s.full_path() == "/";
    if !(root || !s.is_parametric()) {
        return Vec::new();
    }
    vec![Probe {
        index: 0,
        req: s.raw_request("GET", None, Some("/crossdomain.xml")),
    }]
}

/// The fetched policy file goes through the passive rules (`vinfo-crossdomain`).
fn policy_on(s: &mut Session, idx: u32) -> Vec<Probe> {
    if s.failed() {
        return Vec::new();
    }
    if s.res(idx).fetch_fail {
        s.set_failed();
    } else {
        s.response_check(idx);
    }
    Vec::new()
}
