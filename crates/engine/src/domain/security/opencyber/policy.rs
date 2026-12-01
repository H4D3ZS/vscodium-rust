//! Per-tool rules, deny by default. A tool not named here is refused.

use super::argv;
use super::engagement::LoadedEngagement;
use crate::domain::security::scope::Tier;
use serde_json::{Map, Value};

/// No target and no engagement namespace.
const PASSIVE: &[&str] = &[
    "oc_catalog",
    "oc_doctor",
    "oc_jwt_decode",
    "oc_payload_encode",
    "oc_extract_indicators",
    "oc_technology_hints",
    "oc_recommend_tools",
    "oc_attack_chain",
    "oc_scan_summary",
    "oc_assets_status",
    "oc_offline_status",
];

/// Offline work inside the engagement namespace: only the id needs forcing.
const ENGAGEMENT_BOUND: &[&str] = &[
    "oc_engagement_get",
    "oc_workspace_list",
    "oc_workspace_read",
    "oc_result_get",
    "oc_result_list",
    "oc_audit_log",
    "oc_audit_verify",
    "oc_authorization_get",
    "oc_file_triage",
    "oc_log_timeline",
    "oc_pcap_triage",
    "oc_file_hashes",
    "oc_finding_report",
    "oc_jwt_audit",
];

/// The only tools usable before `engagement_id` is filled in.
const BEFORE_ID: &[&str] = &["oc_catalog", "oc_doctor"];

const HTTP_KEYS: &[&str] = &[
    "method",
    "url",
    "headers",
    "body",
    "follow_redirects",
    "timeout",
    "engagement_id",
];
const EXEC_KEYS: &[&str] = &[
    "tool",
    "engagement_id",
    "arguments",
    "working_directory",
    "stdin",
];

type Args = Map<String, Value>;

/// Checks one call and returns the arguments that may be forwarded.
pub fn apply(loaded: &LoadedEngagement, tool: &str, args: Value) -> Result<Value, String> {
    let mut args = match args {
        Value::Object(map) => map,
        Value::Null => Map::new(),
        _ => return Err("arguments must be a JSON object".into()),
    };
    if tool == "oc_engagement_create" {
        return Ok(create_args(loaded, &args));
    }
    if BEFORE_ID.contains(&tool) {
        return Ok(Value::Object(args));
    }
    let id = loaded.engagement.engagement_id.as_str();
    if id.is_empty() {
        return Err(
            "`engagement_id` is empty: call oc_engagement_create, then ask the user \
                    to paste the returned id into the engagement file and re-approve it"
                .into(),
        );
    }
    if PASSIVE.contains(&tool) {
        return Ok(Value::Object(args));
    }
    if tool == "oc_http_request" {
        check_http(loaded, &mut args)?;
    } else if tool == "oc_execute" {
        let inner = args
            .get("tool")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        check_exec(loaded, &inner, &mut args)?;
    } else if argv::policy_for(tool).is_some() {
        check_exec(loaded, tool, &mut args)?;
    } else if !ENGAGEMENT_BOUND.contains(&tool) {
        return Err(not_covered(tool));
    }
    args.insert("engagement_id".into(), Value::String(id.to_string()));
    Ok(Value::Object(args))
}

/// The safety tier of a call that already passed [`apply`].
pub fn tier_of(tool: &str, cleared: &Value) -> Tier {
    let name = match tool {
        "oc_execute" => cleared["tool"].as_str().unwrap_or_default(),
        other => other,
    };
    match name {
        "oc_subfinder" => Tier::Passive,
        "oc_httpx" | "oc_nmap" | "oc_http_request" => Tier::Active,
        "oc_nuclei" | "oc_ffuf" => Tier::Intrusive,
        n if PASSIVE.contains(&n) || ENGAGEMENT_BOUND.contains(&n) || BEFORE_ID.contains(&n) => {
            Tier::Passive
        }
        _ => Tier::Intrusive,
    }
}

/// Host keys of a cleared call, for per-target rate limiting.
pub fn targets_of(cleared: &Value) -> Vec<String> {
    let host_of = |raw: &str| match url::Url::parse(raw) {
        Ok(url) if raw.contains("://") => url.host_str().map(str::to_string),
        _ => Some(raw.to_string()),
    };
    let mut out: Vec<String> = cleared["url"]
        .as_str()
        .and_then(host_of)
        .into_iter()
        .collect();
    if let Some(argv) = cleared["arguments"].as_array() {
        let tokens = argv
            .iter()
            .filter_map(Value::as_str)
            .filter(|t| !t.starts_with('-'));
        out.extend(
            tokens
                .filter(|t| t.contains('.') || t.contains(':'))
                .filter_map(host_of),
        );
    }
    out
}

fn not_covered(tool: &str) -> String {
    format!(
        "'{tool}' is blocked: the scope guard cannot verify its targets. Use oc_http_request, \
         or oc_execute with one of: {}",
        argv::supported_tools()
    )
}

/// The server-side engagement gets exactly the local scope, never the model's.
fn create_args(loaded: &LoadedEngagement, args: &Args) -> Value {
    let objective = args
        .get("objective")
        .and_then(Value::as_str)
        .unwrap_or_default();
    serde_json::json!({
        "name": loaded.engagement.program,
        "targets": loaded.engagement.in_scope,
        "objective": objective,
    })
}

fn reject_unknown_keys(args: &Args, allowed: &[&str]) -> Result<(), String> {
    match args.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(key) => Err(format!(
            "argument '{key}' is not allowed by the scope guard"
        )),
        None => Ok(()),
    }
}

fn check_http(loaded: &LoadedEngagement, args: &mut Args) -> Result<(), String> {
    reject_unknown_keys(args, HTTP_KEYS)?;
    let url = args
        .get("url")
        .and_then(Value::as_str)
        .ok_or("`url` is required")?;
    if !url.contains("://") {
        return Err("`url` must start with http:// or https://".into());
    }
    loaded.scope.check(url)?;
    match args.get("headers") {
        None | Some(Value::Null) => {}
        Some(Value::Object(headers)) => {
            if let Some(name) = headers.keys().find(|n| !argv::is_safe_header_name(n)) {
                return Err(format!("header '{name}' is not allowed"));
            }
        }
        Some(_) => return Err("`headers` must be an object".into()),
    }
    // A redirect could leave scope; the agent must request the new URL itself.
    args.insert("follow_redirects".into(), Value::Bool(false));
    Ok(())
}

fn check_exec(loaded: &LoadedEngagement, tool: &str, args: &mut Args) -> Result<(), String> {
    reject_unknown_keys(args, EXEC_KEYS)?;
    let policy = argv::policy_for(tool).ok_or_else(|| not_covered(tool))?;
    let blank = |v: &Value| v.is_null() || v.as_str() == Some("");
    if args.get("stdin").is_some_and(|v| !blank(v)) {
        return Err("`stdin` is not allowed: it can carry unchecked targets".into());
    }
    if args
        .get("working_directory")
        .is_some_and(|v| !blank(v) && v.as_str() != Some("."))
    {
        return Err("`working_directory` must be '.'".into());
    }
    let argv: Vec<String> = args
        .get("arguments")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .ok_or("`arguments` must be an array of strings")?;
    let checked = argv::check(policy, &loaded.scope, &argv)?;
    args.insert("arguments".into(), serde_json::json!(checked));
    Ok(())
}
