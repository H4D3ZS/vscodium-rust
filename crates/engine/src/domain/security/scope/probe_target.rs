//! Scope authorization for active HTTP probing (httpx-style). Each requested
//! target's host must lie inside the engagement's in-scope set (an exact host,
//! or a `*.domain` wildcard covering it); out-of-scope targets are dropped, not
//! probed. Active tier: it connects to the target but only reads.

use super::engagement::{self, LoadedEngagement};
use super::guard::{Guard, HarnessPolicy, Reviewed};
use super::tier::Tier;
use super::web_target::host_of;
use serde_json::{json, Value};
use std::path::Path;

pub const HARNESS_ID: &str = "web-probe";

/// Engagement-side rules for active probing: keep only in-scope target hosts,
/// always Active tier.
pub struct ProbePolicy;

impl HarnessPolicy for ProbePolicy {
    fn id(&self) -> &'static str {
        HARNESS_ID
    }
    fn label(&self) -> &'static str {
        "web probing"
    }
    fn review(
        &self,
        loaded: &LoadedEngagement,
        _tool: &str,
        args: Value,
    ) -> Result<Reviewed, String> {
        let targets = args
            .get("targets")
            .and_then(Value::as_array)
            .ok_or("missing `targets`")?;
        let mut hosts: Vec<String> = Vec::new();
        for t in targets {
            let Some(raw) = t.as_str() else { continue };
            if let Ok(host) = host_of(raw) {
                if loaded.scope.check(&host).is_ok() && !hosts.contains(&host) {
                    hosts.push(host);
                }
            }
        }
        if hosts.is_empty() {
            return Err("none of the requested targets are inside the approved scope".into());
        }
        Ok(Reviewed {
            args,
            tier: Tier::Active,
            targets: hosts,
        })
    }
}

/// Authorize active probing of `targets`; returns the in-scope host list to
/// probe. Errors only when nothing is in scope (or the engagement is not
/// authorized/approved).
pub fn authorize_probe(
    guard: &Guard,
    workspace: &Path,
    tool: &str,
    targets: &[String],
) -> Result<Vec<String>, String> {
    let loaded = engagement::load(workspace);
    let policy = ProbePolicy;
    guard
        .authorize(
            &policy,
            &loaded,
            workspace,
            tool,
            json!({ "targets": targets }),
        )
        .map(|reviewed| reviewed.targets)
        .map_err(|why| {
            format!(
                "'{tool}' is not authorized to probe these targets: {why}. Open an authorized, \
                 approved engagement whose `in_scope` covers the hosts."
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
    fn keeps_in_scope_hosts_and_drops_the_rest() {
        let eng = loaded("*.example.com");
        let reviewed = ProbePolicy
            .review(
                &eng,
                "recon_probe",
                json!({ "targets": ["https://api.example.com/x", "evil.test", "www.example.com"] }),
            )
            .unwrap();
        assert_eq!(reviewed.tier, Tier::Active);
        assert_eq!(
            reviewed.targets,
            vec!["api.example.com".to_string(), "www.example.com".to_string()]
        );
    }

    #[test]
    fn all_out_of_scope_is_refused() {
        let eng = loaded("*.example.com");
        assert!(ProbePolicy
            .review(&eng, "recon_probe", json!({ "targets": ["evil.test"] }))
            .is_err());
    }
}
