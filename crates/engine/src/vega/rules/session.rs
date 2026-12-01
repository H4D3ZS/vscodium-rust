//! Per-path state an injection rule works against.

use crate::vega::fingerprint::ResponseFingerprint;
use crate::vega::model::{HttpRequest, HttpResponse, PathState};
use crate::vega::rules::{uri_path, Finding};
use std::collections::{BTreeMap, HashSet};

/// Index meaning "the unaltered baseline response" in fingerprint comparisons.
pub const BASELINE: i64 = -1;

/// A request/response pair a rule has had answered.
pub struct Saved {
    pub req: HttpRequest,
    pub res: HttpResponse,
    pub fp: u64,
}

pub struct Session {
    pub ps: PathState,
    pub baseline: HttpResponse,
    pub baseline_fp: u64,
    saved: BTreeMap<u32, Saved>,
    pub findings: Vec<Finding>,
    pub checks: Vec<u32>,
    props: BTreeMap<String, i64>,
    seen: HashSet<String>,
    count: u32,
    failed: bool,
    xss_id: u32,
    empty: HttpResponse,
    empty_req: HttpRequest,
}

impl Session {
    pub fn new(ps: &PathState, baseline: HttpResponse) -> Self {
        let baseline_fp = ResponseFingerprint::compute(&baseline).raw();
        Self {
            ps: ps.clone(),
            baseline,
            baseline_fp,
            saved: BTreeMap::new(),
            findings: Vec::new(),
            checks: Vec::new(),
            props: BTreeMap::new(),
            seen: HashSet::new(),
            count: 0,
            failed: false,
            xss_id: 0,
            empty: HttpResponse::default(),
            empty_req: HttpRequest::default(),
        }
    }

    pub fn store(&mut self, idx: u32, req: HttpRequest, res: HttpResponse) {
        let fp = ResponseFingerprint::compute(&res).raw();
        self.saved.insert(idx, Saved { req, res, fp });
    }

    pub fn has_saved(&self, idx: u32) -> bool {
        self.saved.contains_key(&idx)
    }

    pub fn saved(&self) -> &BTreeMap<u32, Saved> {
        &self.saved
    }

    pub fn is_parametric(&self) -> bool {
        self.ps.is_parametric()
    }

    pub fn param_name(&self) -> String {
        self.ps
            .fuzzable_parameter()
            .map(|p| p.name.clone())
            .unwrap_or_default()
    }

    pub fn param_value(&self) -> String {
        self.ps
            .fuzzable_parameter()
            .map(|p| p.value.clone())
            .unwrap_or_default()
    }

    pub fn req(&self, idx: u32) -> &HttpRequest {
        self.saved.get(&idx).map_or(&self.empty_req, |s| &s.req)
    }

    pub fn res(&self, idx: u32) -> &HttpResponse {
        self.saved.get(&idx).map_or(&self.empty, |s| &s.res)
    }

    fn fp(&self, idx: i64) -> Option<u64> {
        if idx < 0 {
            Some(self.baseline_fp)
        } else {
            self.saved.get(&(idx as u32)).map(|s| s.fp)
        }
    }

    /// Do two saved responses (or `BASELINE`) share a fingerprint?
    pub fn fp_match(&self, a: i64, b: i64) -> bool {
        self.fp(a) == self.fp(b)
    }

    pub fn incr_count(&mut self) -> u32 {
        self.count += 1;
        self.count
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    pub fn set_failed(&mut self) {
        self.failed = true;
    }

    pub fn prop(&self, key: &str) -> i64 {
        self.props.get(key).copied().unwrap_or(0)
    }

    pub fn set_prop(&mut self, key: &str, v: i64) {
        self.props.insert(key.to_string(), v);
    }

    pub fn alert(&mut self, f: Finding) {
        if !f.key.is_empty() {
            self.seen.insert(f.key.clone());
        }
        self.findings.push(f);
    }

    pub fn alert_exists(&self, key: &str) -> bool {
        self.seen.contains(key)
    }

    /// Ask the engine to run the passive rules over saved response `idx`.
    pub fn response_check(&mut self, idx: u32) {
        self.checks.push(idx);
    }

    pub fn next_xss_id(&mut self) -> u32 {
        self.xss_id += 1;
        self.xss_id
    }

    /// Dedupe key base shared by the SQL rules: `vinfo-sql-inject:<path>?<get|post>?<param>`.
    pub fn sql_key(&self) -> String {
        let how = if self.ps.is_post_target {
            "post"
        } else {
            "get"
        };
        format!(
            "vinfo-sql-inject:{}?{}?{}",
            uri_path(&self.ps.uri),
            how,
            self.param_name()
        )
    }

    /// Request fuzzing the active parameter (value replaced, or appended to).
    /// `None` when the path has no fuzzable parameter.
    pub fn altered(&self, payload: &str, append: bool) -> Option<HttpRequest> {
        self.ps.fuzz_index?;
        Some(self.build_altered(payload, append, |s| urlencoding::encode(s).into_owned()))
    }

    /// Same request, encoded like JavaScript's `encodeURIComponent` (leaves `!'()*` bare).
    pub fn altered_js(&self, payload: &str, append: bool) -> HttpRequest {
        self.build_altered(payload, append, encode_component)
    }

    fn build_altered(
        &self,
        payload: &str,
        append: bool,
        enc: impl Fn(&str) -> String,
    ) -> HttpRequest {
        let idx = self.ps.fuzz_index.unwrap_or(0);
        let fuzz = if append {
            format!("{}{}", self.param_value(), payload)
        } else {
            payload.to_string()
        };
        let body = self
            .ps
            .params
            .iter()
            .enumerate()
            .map(|(i, p)| {
                format!(
                    "{}={}",
                    enc(&p.name),
                    enc(if i == idx { &fuzz } else { &p.value })
                )
            })
            .collect::<Vec<_>>()
            .join("&");
        let base = self.ps.uri.split('?').next().unwrap_or("").to_string();
        if self.ps.is_post_target {
            let mut r = HttpRequest {
                method: "POST".into(),
                uri: base,
                body,
                ..Default::default()
            };
            r.add_header("Content-Type", "application/x-www-form-urlencoded");
            r
        } else {
            HttpRequest {
                method: "GET".into(),
                uri: format!("{base}?{body}"),
                ..Default::default()
            }
        }
    }

    /// A parameterless request to this path (or another path/host on the same origin).
    pub fn raw_request(&self, method: &str, host: Option<&str>, path: Option<&str>) -> HttpRequest {
        let uri = match (host, path) {
            (Some(h), Some(p)) => format!("http://{h}{p}"),
            (_, Some(p)) => format!("{}{}", origin(&self.ps.uri), p),
            _ => self.ps.uri.clone(),
        };
        HttpRequest {
            method: method.into(),
            uri,
            ..Default::default()
        }
    }

    /// Path plus query of the path-state URI (`/` when absent), fragment dropped.
    pub fn full_path(&self) -> String {
        full_path(&self.ps.uri)
    }

    pub fn http_host(&self) -> String {
        let rest = self.ps.uri.split_once("://").map_or("", |x| x.1);
        rest.split('/').next().unwrap_or("").to_string()
    }
}

/// `scheme://authority` of a URL, or empty.
pub fn origin(uri: &str) -> String {
    match uri.split_once("://") {
        Some((s, rest)) => format!("{s}://{}", rest.split('/').next().unwrap_or("")),
        None => String::new(),
    }
}

pub fn full_path(uri: &str) -> String {
    let rest = uri.split_once("://").map_or("", |x| x.1);
    match rest.find('/') {
        Some(i) => rest[i..].split('#').next().unwrap_or("/").to_string(),
        None => "/".into(),
    }
}

fn encode_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
