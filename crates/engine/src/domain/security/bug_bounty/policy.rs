//! Per-tool rules for claude-bug-bounty's MCP server, deny by default.
//!
//! The tier of each tool comes from upstream's own `policy/tool_meta.py`
//! (`read_only`, `active_testing`, `network_access`, `requires_approval`):
//! read-only tools are passive, `bughunter_validate` replays a PoC (active),
//! and everything with `active_testing` is intrusive. A tool not listed here
//! is refused, and anything that smells like a credential attack (spray,
//! kerbrute, brute force, ...) is forced to destructive-manual.

use crate::domain::security::scope::engagement::LoadedEngagement;
use crate::domain::security::scope::tier::is_credential_attack;
use crate::domain::security::scope::{HarnessPolicy, Reviewed, Tier};
use serde_json::{Map, Value};

pub const HARNESS_ID: &str = "claude-bug-bounty";

/// `(tool, tier)`; upstream `TOOL_META` at the pinned commit.
const TOOLS: &[(&str, Tier)] = &[
    ("bughunter_scope_check", Tier::Passive),
    ("bughunter_get_scope", Tier::Passive),
    ("bughunter_attack_surface", Tier::Passive),
    ("bughunter_subdomains", Tier::Passive),
    ("bughunter_endpoints", Tier::Passive),
    ("bughunter_parameters", Tier::Passive),
    ("bughunter_list_findings", Tier::Passive),
    ("bughunter_get_finding", Tier::Passive),
    ("bughunter_get_validation", Tier::Passive),
    ("bughunter_generate_report", Tier::Passive),
    ("bughunter_get_report", Tier::Passive),
    ("bughunter_get_evidence", Tier::Passive),
    ("bughunter_memory_search", Tier::Passive),
    ("bughunter_memory_get", Tier::Passive),
    ("bughunter_memory_patterns", Tier::Passive),
    ("bughunter_leads", Tier::Passive),
    ("bughunter_next_lead", Tier::Passive),
    ("bughunter_update_lead", Tier::Passive),
    ("bughunter_program", Tier::Passive),
    ("bughunter_program_policy", Tier::Passive),
    ("bughunter_validate", Tier::Active),
    ("bughunter_research", Tier::Intrusive),
    ("bughunter_recon", Tier::Intrusive),
    ("bughunter_hunt", Tier::Intrusive),
    ("bughunter_hunt_class", Tier::Intrusive),
];

const ALLOWED_KEYS: &[&str] = &[
    "target",
    "mode",
    "scope_domains",
    "program_context",
    "approve",
    "limit",
    "vuln_class",
    "path",
    "finding_id",
    "query",
    "tech",
    "lead_id",
    "status",
    "note",
    "handle",
];

pub fn tier_of(tool: &str) -> Option<Tier> {
    TOOLS
        .iter()
        .find(|(name, _)| *name == tool)
        .map(|(_, tier)| *tier)
}

/// True if any string in `value` names a credential attack.
fn mentions_credential_attack(value: &Value) -> bool {
    match value {
        Value::String(s) => is_credential_attack(s),
        Value::Array(items) => items.iter().any(mentions_credential_attack),
        Value::Object(map) => map
            .iter()
            .any(|(k, v)| is_credential_attack(k) || mentions_credential_attack(v)),
        _ => false,
    }
}

/// Upstream cannot be told about exclusions, so tools that choose their own
/// hosts or paths only run when there are none to honor.
fn check_exclusions(loaded: &LoadedEngagement, tool: &str) -> Result<(), String> {
    if loaded.engagement.out_of_scope.is_empty() {
        return Ok(());
    }
    Err(format!(
        "'{tool}' crawls on its own and claude-bug-bounty cannot honor `out_of_scope`; \
         use its passive tools, or run it on an engagement without exclusions"
    ))
}

fn clean_path(path: &str) -> bool {
    !path.starts_with('/') && !path.contains('\\') && !path.split('/').any(|s| s == "..")
}

fn domains_of(loaded: &LoadedEngagement) -> Vec<Value> {
    let plain = |e: &&String| !e.contains("://") && !e.contains('/');
    loaded
        .engagement
        .in_scope
        .iter()
        .filter(plain)
        .map(|e| Value::String(e.clone()))
        .collect()
}

fn review_args(
    loaded: &LoadedEngagement,
    tool: &str,
    tier: Tier,
    args: Value,
) -> Result<Reviewed, String> {
    let mut map = match args {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => return Err("arguments must be a JSON object".into()),
    };
    if let Some(key) = map.keys().find(|k| !ALLOWED_KEYS.contains(&k.as_str())) {
        return Err(format!(
            "argument '{key}' is not allowed by the scope guard"
        ));
    }
    let attack =
        is_credential_attack(tool) || mentions_credential_attack(&Value::Object(map.clone()));
    let tier = if attack {
        Tier::DestructiveManual
    } else {
        tier
    };
    let mut targets = Vec::new();
    if let Some(target) = map
        .get("target")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
    {
        loaded.scope.check(target)?;
        targets.push(target.to_string());
    }
    if tier > Tier::Passive {
        check_exclusions(loaded, tool)?;
    }
    if map
        .get("path")
        .and_then(Value::as_str)
        .is_some_and(|p| !clean_path(p))
    {
        return Err("`path` must be relative and stay inside the findings folder".into());
    }
    // The server's own scope and approval flags are set by us, never the model.
    if map.contains_key("scope_domains") || tier > Tier::Passive {
        map.insert("scope_domains".into(), Value::Array(domains_of(loaded)));
    }
    map.remove("approve");
    if tier > Tier::Passive {
        map.insert("approve".into(), Value::Bool(true));
    }
    Ok(Reviewed {
        args: Value::Object(map),
        tier,
        targets,
    })
}

pub struct BugBountyPolicy;

impl HarnessPolicy for BugBountyPolicy {
    fn id(&self) -> &'static str {
        HARNESS_ID
    }

    fn label(&self) -> &'static str {
        "claude-bug-bounty"
    }

    fn review(
        &self,
        loaded: &LoadedEngagement,
        tool: &str,
        args: Value,
    ) -> Result<Reviewed, String> {
        // A credential-attack tool name is refused-until-approved even if unlisted.
        let tier = match (tier_of(tool), is_credential_attack(tool)) {
            (Some(tier), _) => tier,
            (None, true) => Tier::DestructiveManual,
            (None, false) => {
                return Err(format!(
                    "'{tool}' is blocked: the scope guard has no rules for it"
                ));
            }
        };
        review_args(loaded, tool, tier, args)
    }
}
