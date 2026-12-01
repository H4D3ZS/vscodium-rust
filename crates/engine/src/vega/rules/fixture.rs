//! Shared parity-fixture types and the deterministic fake server.
//!
//! The fixtures under `parity/*.json` hold synthetic requests/responses plus the
//! findings Vega's original JS modules produced for them (recorded once, before
//! the JS runtime was deleted). The Rust rules must reproduce those findings.

use crate::vega::model::{HttpRequest, HttpResponse, PathState};
use serde::{Deserialize, Serialize};

/// One finding, reduced to the fields that matter for comparison.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Out {
    pub type_key: String,
    pub resource: String,
    pub key: String,
    pub output: String,
    pub detection_type: Option<String>,
}

/// What the original JS module produced for a case.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct JsOut {
    pub alerts: Vec<Out>,
    /// Set when the JS host threw (missing shim API, Rhino-only syntax, ...).
    pub error: Option<String>,
    /// Requests the module submitted, in order (injection modules).
    #[serde(default)]
    pub requests: Vec<HttpRequest>,
    /// Saved-response indices passed to `ctx.responseChecks`.
    #[serde(default)]
    pub checks: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PassiveCase {
    pub module: String,
    pub name: String,
    pub request: HttpRequest,
    pub response: HttpResponse,
    /// Set only where the JS result is known to be degraded; the Rust rule is
    /// then checked against these alert type keys instead of the JS output.
    pub intended: Option<Vec<String>>,
    pub js: JsOut,
}

/// A canned server reply: matches when every `when` substring occurs in the
/// (percent-decoded) request text.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerRule {
    pub when: Vec<String>,
    pub res: HttpResponse,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InjCase {
    pub module: String,
    pub name: String,
    pub ps: PathState,
    pub baseline: HttpResponse,
    pub rules: Vec<ServerRule>,
    pub default: HttpResponse,
    pub intended: Option<Vec<String>>,
    pub js: JsOut,
}

/// Answer `req` from the first matching rule, else `default`.
pub fn serve(rules: &[ServerRule], default: &HttpResponse, req: &HttpRequest) -> HttpResponse {
    let dec = |s: &str| {
        urlencoding::decode(s)
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| s.to_string())
    };
    let heads: Vec<String> = req
        .headers
        .iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect();
    let hay = format!(
        "{} {} {} {}",
        req.method,
        dec(&req.uri),
        dec(&req.body),
        heads.join(" ")
    );
    rules
        .iter()
        .find(|r| r.when.iter().all(|w| hay.contains(w.as_str())))
        .map_or_else(|| default.clone(), |r| r.res.clone())
}

pub fn fixture_path(name: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/vega/rules/parity")
        .join(name)
}
