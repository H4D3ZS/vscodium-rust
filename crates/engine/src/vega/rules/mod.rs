//! Native Vega detection rules.
//!
//! Detection logic originally shipped as Subgraph Vega's JavaScript modules
//! (EPL-1.0) is reimplemented here as Rust rules behind two small traits:
//! [`ResponseRule`] inspects one response, [`InjectionRule`] generates probes for
//! a parameter and judges the answers. [`Registry::builtin`] lists them all.

/// Compile a regex once per call site.
macro_rules! re {
    ($p:expr) => {{
        static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        R.get_or_init(|| regex::Regex::new($p).expect("valid built-in regex"))
    }};
}

pub mod alert_defs;
mod driver;
mod inject_cmd;
mod inject_files;
mod inject_misc;
mod inject_reflect;
mod inject_sql;
mod passive_cookies;
mod passive_crossdomain;
mod passive_forms;
mod passive_headers;
mod passive_html;
mod passive_leaks;
mod passive_pages;
mod passive_pii;
mod session;
mod text;

#[cfg(test)]
mod fixture;
#[cfg(test)]
mod parity;

pub use driver::{run_with, Driver, Outcome, MAX_FETCHES, MAX_ROUNDS};
pub use session::Session;

use crate::vega::model::{Alert, HttpRequest, HttpResponse};
use std::sync::OnceLock;

/// A detection before it is resolved against the alert catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Finding {
    pub type_key: String,
    pub resource: String,
    pub key: String,
    pub output: String,
    pub detection_type: Option<String>,
}

impl Finding {
    pub fn new(type_key: &str, resource: &str, key: String, output: String) -> Self {
        Self {
            type_key: type_key.into(),
            resource: resource.into(),
            key,
            output,
            detection_type: None,
        }
    }

    pub fn detection(mut self, d: &str) -> Self {
        self.detection_type = Some(d.into());
        self
    }

    pub fn into_alert(self, timestamp_ms: u64) -> Alert {
        let (title, severity) = alert_defs::lookup(&self.type_key);
        Alert {
            type_key: self.type_key,
            title,
            severity,
            resource: self.resource,
            key: self.key,
            output: self.output,
            detection_type: self.detection_type,
            request_id: None,
            response_id: None,
            extra: Default::default(),
            timestamp_ms,
        }
    }
}

/// Request URI without its query string.
pub fn uri_path(uri: &str) -> String {
    uri.split('?').next().unwrap_or(uri).to_string()
}

/// Passive rule: looks at one request/response pair.
pub trait ResponseRule: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn check(&self, req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>);
}

/// A request an injection rule wants sent, tagged with its slot index.
#[derive(Debug, Clone)]
pub struct Probe {
    pub index: u32,
    pub req: HttpRequest,
}

/// Active rule: generates probes and evaluates the responses.
pub trait InjectionRule: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    /// Slow or aggressive rules run only when explicitly selected.
    fn default_enabled(&self) -> bool {
        true
    }
    /// First batch of probes for the session's path.
    fn start(&self, s: &mut Session) -> Vec<Probe>;
    /// Called once per answered probe, in order; returns follow-up probes.
    fn on_response(&self, s: &mut Session, idx: u32) -> Vec<Probe>;
}

pub struct Registry {
    pub response: Vec<Box<dyn ResponseRule>>,
    pub injection: Vec<Box<dyn InjectionRule>>,
}

impl Registry {
    pub fn builtin() -> &'static Registry {
        static REG: OnceLock<Registry> = OnceLock::new();
        REG.get_or_init(|| {
            let mut response: Vec<Box<dyn ResponseRule>> = Vec::new();
            passive_cookies::register(&mut response);
            passive_crossdomain::register(&mut response);
            passive_forms::register(&mut response);
            passive_headers::register(&mut response);
            passive_html::register(&mut response);
            passive_leaks::register(&mut response);
            passive_pages::register(&mut response);
            passive_pii::register(&mut response);
            response.sort_by_key(|r| r.id());
            let mut injection: Vec<Box<dyn InjectionRule>> = Vec::new();
            inject_cmd::register(&mut injection);
            inject_files::register(&mut injection);
            inject_misc::register(&mut injection);
            inject_reflect::register(&mut injection);
            inject_sql::register(&mut injection);
            injection.sort_by_key(|r| r.id());
            Registry {
                response,
                injection,
            }
        })
    }

    pub fn response_rule(&self, id: &str) -> Option<&dyn ResponseRule> {
        self.response
            .iter()
            .find(|r| r.id() == id)
            .map(|b| b.as_ref())
    }

    pub fn injection_rule(&self, id: &str) -> Option<&dyn InjectionRule> {
        self.injection
            .iter()
            .find(|r| r.id() == id)
            .map(|b| b.as_ref())
    }

    /// Run every passive rule over one pair.
    pub fn run_passive(&self, req: &HttpRequest, res: &HttpResponse) -> Vec<Finding> {
        let mut out = Vec::new();
        for r in &self.response {
            r.check(req, res, &mut out);
        }
        out
    }
}

/// Passive rule backed by a plain function.
pub struct FnRule {
    pub id: &'static str,
    pub name: &'static str,
    pub f: fn(&HttpRequest, &HttpResponse, &mut Vec<Finding>),
}

impl ResponseRule for FnRule {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &'static str {
        self.name
    }
    fn check(&self, req: &HttpRequest, res: &HttpResponse, out: &mut Vec<Finding>) {
        (self.f)(req, res, out)
    }
}

/// Injection rule backed by two plain functions.
pub struct FnInj {
    pub id: &'static str,
    pub name: &'static str,
    pub enabled: bool,
    pub start: fn(&mut Session) -> Vec<Probe>,
    pub on: fn(&mut Session, u32) -> Vec<Probe>,
}

impl InjectionRule for FnInj {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &'static str {
        self.name
    }
    fn default_enabled(&self) -> bool {
        self.enabled
    }
    fn start(&self, s: &mut Session) -> Vec<Probe> {
        (self.start)(s)
    }
    fn on_response(&self, s: &mut Session, idx: u32) -> Vec<Probe> {
        (self.on)(s, idx)
    }
}
