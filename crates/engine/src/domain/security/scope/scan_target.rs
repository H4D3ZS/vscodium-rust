//! Scope authorization for active vulnerability scanning (nuclei-style). The
//! target URL's host must lie inside the engagement's in-scope set. Intrusive
//! tier: it sends template payloads, so an engagement capped below intrusive
//! refuses it.

use super::engagement::{self, LoadedEngagement};
use super::guard::{Guard, HarnessPolicy, Reviewed};
use super::tier::Tier;
use super::web_target::host_of;
use serde_json::{json, Value};
use std::path::Path;

pub const HARNESS_ID: &str = "web-scan";

/// Engagement-side rules for active scanning: host in scope, Intrusive tier.
pub struct ScanPolicy;

impl HarnessPolicy for ScanPolicy {
    fn id(&self) -> &'static str {
        HARNESS_ID
    }
    fn label(&self) -> &'static str {
        "web scanning"
    }
    fn review(
        &self,
        loaded: &LoadedEngagement,
        _tool: &str,
        args: Value,
    ) -> Result<Reviewed, String> {
        let url = args
            .get("url")
            .and_then(Value::as_str)
            .ok_or("missing `url`")?;
        let host = host_of(url)?;
        loaded.scope.check(&host)?;
        Ok(Reviewed {
            args,
            tier: Tier::Intrusive,
            targets: vec![host],
        })
    }
}

/// Validate that scanning `url` is authorized under the workspace engagement.
pub fn authorize_scan(
    guard: &Guard,
    workspace: &Path,
    tool: &str,
    url: &str,
) -> Result<(), String> {
    let loaded = engagement::load(workspace);
    guard
        .authorize(&ScanPolicy, &loaded, workspace, tool, json!({ "url": url }))
        .map(|_| ())
        .map_err(|why| {
            format!(
                "'{tool}' is not authorized to scan {url}: {why}. Authorize the host with \
                 `/scope add <domain>` or an approved workspace engagement (scanning needs the \
                 intrusive tier)."
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded(in_scope: &str) -> LoadedEngagement {
        engagement::parse(&format!(
            "program = \"p\"\nauthorized = true\nin_scope = [\"{in_scope}\"]\n"
        ))
        .unwrap()
    }

    #[test]
    fn in_scope_host_is_intrusive_and_out_of_scope_refused() {
        let eng = loaded("*.example.com");
        let ok = ScanPolicy
            .review(
                &eng,
                "nuclei_scan",
                json!({ "url": "https://api.example.com/" }),
            )
            .unwrap();
        assert_eq!(ok.tier, Tier::Intrusive);
        assert_eq!(ok.targets, vec!["api.example.com".to_string()]);
        assert!(ScanPolicy
            .review(&eng, "nuclei_scan", json!({ "url": "https://evil.test/" }))
            .is_err());
    }
}
