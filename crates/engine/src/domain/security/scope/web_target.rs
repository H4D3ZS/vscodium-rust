//! Scope authorization for active web testing — the `http_intruder`,
//! `http_repeater`, OAST and web-APEX agent tools. The target host must lie
//! inside the workspace's authorized, operator-approved engagement
//! (`domain/security/scope`). The agent can never approve a target itself, and
//! parameterised brute-force / credential tools are destructive-manual, so the
//! guard queues each call for an explicit per-call operator approval.

use super::engagement::{self, LoadedEngagement};
use super::guard::{Guard, HarnessPolicy, Reviewed};
use super::tier::{is_credential_attack, Tier};
use serde_json::{json, Value};
use std::path::Path;

pub const HARNESS_ID: &str = "web-http";

/// Host of a URL (or a bare `host[:port]`), with the intruder `§` payload marker
/// neutralised so a placeholder in the path/query can never corrupt host parsing.
pub fn host_of(url: &str) -> Result<String, String> {
    let cleaned = url.trim().replace('§', "x");
    let parsed = url::Url::parse(&cleaned)
        .or_else(|_| url::Url::parse(&format!("http://{cleaned}")))
        .map_err(|e| format!("not a valid URL '{url}': {e}"))?;
    parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("no host in URL '{url}'"))
}

/// Engagement-side rules for active web tools: the target host must be in scope.
pub struct WebHttpPolicy;

impl HarnessPolicy for WebHttpPolicy {
    fn id(&self) -> &'static str {
        HARNESS_ID
    }
    fn label(&self) -> &'static str {
        "web testing"
    }
    fn review(
        &self,
        loaded: &LoadedEngagement,
        tool: &str,
        args: Value,
    ) -> Result<Reviewed, String> {
        let url = args
            .get("url")
            .and_then(Value::as_str)
            .ok_or("missing `url`")?;
        let host = host_of(url)?;
        // The host must be inside the engagement's in_scope set.
        loaded.scope.check(&host)?;
        // Parameterised brute-force / credential attacks are destructive-manual:
        // the guard then queues each exact call for an explicit operator approval.
        let tier = if is_credential_attack(tool) || tool.contains("intruder") {
            Tier::DestructiveManual
        } else {
            Tier::Active
        };
        Ok(Reviewed {
            args,
            tier,
            targets: vec![host],
        })
    }
}

/// Validate that `tool` may hit `url`'s host under the workspace engagement.
/// Enforces, in order: engagement authorized + operator-approved, host in scope,
/// tier cap, per-call approval for credential attacks, and the per-target rate
/// limit. Returns `Ok` only when the call is fully authorized.
pub fn authorize_url(guard: &Guard, workspace: &Path, tool: &str, url: &str) -> Result<(), String> {
    let loaded = engagement::load(workspace);
    let policy = WebHttpPolicy;
    guard
        .authorize(&policy, &loaded, workspace, tool, json!({ "url": url }))
        .map(|_| ())
        .map_err(|why| {
            format!(
                "'{tool}' is not authorized for {url}: {why}. Open the target's workspace \
                 with an authorized, approved engagement whose `in_scope` lists this host."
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
    fn host_parsing_ignores_the_intruder_marker() {
        assert_eq!(
            host_of("https://t.example.com/login?u=§").unwrap(),
            "t.example.com"
        );
        assert_eq!(host_of("t.example.com").unwrap(), "t.example.com");
        assert!(host_of("").is_err());
    }

    #[test]
    fn out_of_scope_is_refused_and_intruder_is_destructive_manual() {
        let eng = loaded("server.vulnapp.id");
        let pol = WebHttpPolicy;
        let ok = pol
            .review(
                &eng,
                "http_intruder",
                json!({"url":"https://server.vulnapp.id/dvwa/login.php?u=§"}),
            )
            .unwrap();
        assert_eq!(ok.tier, Tier::DestructiveManual);
        assert_eq!(ok.targets, vec!["server.vulnapp.id".to_string()]);
        // Out-of-scope host is refused outright.
        assert!(pol
            .review(&eng, "http_intruder", json!({"url":"https://evil.example/§"}))
            .is_err());
        // A non-credential web tool on an in-scope host is Active tier.
        let scan = pol
            .review(
                &eng,
                "apex_scan_url",
                json!({"url":"https://server.vulnapp.id/"}),
            )
            .unwrap();
        assert_eq!(scan.tier, Tier::Active);
    }
}
