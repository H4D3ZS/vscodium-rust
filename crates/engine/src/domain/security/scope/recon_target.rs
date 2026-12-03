//! Scope authorization for passive recon (subdomain enumeration). The target
//! domain must lie inside the workspace's authorized, operator-approved
//! engagement, and a `*.example.com` entry authorizes enumerating the apex
//! `example.com` (see [`super::matcher::Scope::check_enumeration`]). Passive
//! tier: read-only OSINT, with no packets sent to the target itself.

use super::engagement::{self, LoadedEngagement};
use super::guard::{Guard, HarnessPolicy, Reviewed};
use super::tier::Tier;
use serde_json::{json, Value};
use std::path::Path;

pub const HARNESS_ID: &str = "recon";

/// Engagement-side rules for passive recon: the domain must be enumerable
/// under the engagement's in-scope set, and the call is always Passive tier.
pub struct ReconPolicy;

impl HarnessPolicy for ReconPolicy {
    fn id(&self) -> &'static str {
        HARNESS_ID
    }
    fn label(&self) -> &'static str {
        "passive recon"
    }
    fn review(
        &self,
        loaded: &LoadedEngagement,
        _tool: &str,
        args: Value,
    ) -> Result<Reviewed, String> {
        let domain = args
            .get("domain")
            .and_then(Value::as_str)
            .ok_or("missing `domain`")?
            .to_string();
        loaded.scope.check_enumeration(&domain)?;
        Ok(Reviewed {
            args,
            tier: Tier::Passive,
            targets: vec![domain],
        })
    }
}

/// Validate that passive subdomain enumeration of `domain` is authorized under
/// the workspace engagement. Returns `Ok` only when the call is fully
/// authorized (engagement authorized + operator-approved, domain in scope).
pub fn authorize_enumeration(
    guard: &Guard,
    workspace: &Path,
    tool: &str,
    domain: &str,
) -> Result<(), String> {
    let loaded = engagement::load(workspace);
    let policy = ReconPolicy;
    guard
        .authorize(
            &policy,
            &loaded,
            workspace,
            tool,
            json!({ "domain": domain }),
        )
        .map(|_| ())
        .map_err(|why| {
            format!(
                "'{tool}' is not authorized to enumerate {domain}: {why}. Open the target's \
                 workspace with an authorized, approved engagement whose `in_scope` covers \
                 this domain (e.g. `{domain}` or `*.{domain}`)."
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
    fn wildcard_scope_authorizes_apex_enumeration() {
        let eng = loaded("*.example.com");
        let pol = ReconPolicy;
        let ok = pol
            .review(&eng, "recon_subdomains", json!({ "domain": "example.com" }))
            .unwrap();
        assert_eq!(ok.tier, Tier::Passive);
        assert_eq!(ok.targets, vec!["example.com".to_string()]);
    }

    #[test]
    fn out_of_scope_domain_is_refused() {
        let eng = loaded("*.example.com");
        let pol = ReconPolicy;
        assert!(pol
            .review(&eng, "recon_subdomains", json!({ "domain": "evil.test" }))
            .is_err());
        // A missing domain argument is refused, not panicked on.
        assert!(pol.review(&eng, "recon_subdomains", json!({})).is_err());
    }
}
