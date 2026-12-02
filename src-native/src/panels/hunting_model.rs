//! Data and background work behind the "Hunting" section. No UI code here.

use ::engine::ai_engine::Sentient;
use ::engine::domain::acp::{external, registry};
use ::engine::domain::security::scope::{engagement, evidence};
use ::engine::domain::security::{bug_bounty, opencyber};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const EVIDENCE_ROWS: usize = 12;
const CYBERSTRIKE: &str = "cyberstrike";

#[derive(Clone, Debug)]
pub enum HuntAction {
    Refresh,
    /// Harness id, on/off.
    Toggle(String, bool),
    /// Queued call id, allow/deny.
    Decide(u64, bool),
    ResetBreaker(String),
}

#[derive(Clone, Debug)]
pub struct HarnessRow {
    pub id: String,
    pub name: &'static str,
    pub license: &'static str,
    pub status: String,
    pub enabled: bool,
    /// Highest tier that runs without a prompt, or why there is none.
    pub cap: String,
    pub warning: Option<&'static str>,
    pub breaker_open: bool,
}

#[derive(Clone, Debug)]
pub struct QueuedCall {
    pub id: u64,
    pub harness: String,
    pub tool: String,
    pub tier: String,
    pub summary: String,
}

#[derive(Clone, Debug)]
pub struct ScopeView {
    pub program: String,
    pub in_scope: Vec<String>,
    pub out_of_scope: Vec<String>,
    pub max_tier: String,
    pub approved: bool,
}

#[derive(Clone, Debug)]
pub struct HuntSnapshot {
    pub workspace: PathBuf,
    pub scope: Result<ScopeView, String>,
    pub harnesses: Vec<HarnessRow>,
    pub queue: Vec<QueuedCall>,
    pub evidence: Vec<String>,
    pub message: String,
}

fn mcp_status((enabled, connected): (bool, bool)) -> String {
    match (enabled, connected) {
        (_, true) => "connected",
        (true, false) => "enabled, NOT connected (run `cargo xtask setup --only bug-bounty`?)",
        (false, false) => "off",
    }
    .into()
}

async fn apply(engine: &Sentient, action: HuntAction) -> String {
    let guard = engine.opencyber_guard();
    let result = match action {
        HuntAction::Refresh => return String::new(),
        HuntAction::Decide(id, allow) => {
            let found = guard.decide(id, allow);
            found
                .then(|| if allow { "Allowed once." } else { "Denied." }.to_string())
                .ok_or("Already gone.".to_string())
        }
        HuntAction::ResetBreaker(harness) => {
            guard.reset_breaker(&harness);
            Ok("Circuit breaker reset.".into())
        }
        HuntAction::Toggle(id, on) if id == CYBERSTRIKE => {
            external::set_opted_in(&registry::config_path(), &id, on)
                .map(|()| format!("{id} {}.", if on { "enabled" } else { "disabled" }))
                .map_err(|e| e.to_string())
        }
        HuntAction::Toggle(id, on) => {
            let server = if id == bug_bounty::preset::SERVER_NAME {
                &id
            } else {
                opencyber::preset::SERVER_NAME
            };
            engine
                .set_harness_enabled(server, on)
                .await
                .map(|()| format!("{id} {}.", if on { "enabled" } else { "disabled" }))
                .map_err(|e| format!("{e:#}"))
        }
    };
    result.unwrap_or_else(|e| e)
}

fn scope_view(engine: &Sentient, workspace: &Path) -> (Result<ScopeView, String>, String) {
    let loaded = match engagement::load(workspace) {
        Ok(loaded) => loaded,
        Err(e) => return (Err(e), String::new()),
    };
    let approved = engine
        .opencyber_guard()
        .is_approved(workspace, &loaded.digest);
    let e = loaded.engagement;
    let id = e.engagement_id.clone();
    let view = ScopeView {
        program: e.program,
        in_scope: e.in_scope,
        out_of_scope: e.out_of_scope,
        max_tier: e.max_tier.to_string(),
        approved,
    };
    (Ok(view), id)
}

fn harness_rows(
    engine: &Sentient,
    rt: &tokio::runtime::Runtime,
    workspace: &Path,
) -> Vec<HarnessRow> {
    let cap = |id: &str| {
        engagement::load(workspace).map_or("(no engagement)".into(), |l| {
            l.engagement.cap_for(id).to_string()
        })
    };
    let guard = engine.opencyber_guard();
    let mcp = |name: &str| rt.block_on(engine.harness_server_state(name));
    let oc = mcp(opencyber::preset::SERVER_NAME);
    let bb = mcp(bug_bounty::preset::SERVER_NAME);
    let agent = external::catalog()
        .into_iter()
        .find(|a| a.spec.id == CYBERSTRIKE);
    let cs_on = external::opted_in(&registry::config_path())
        .iter()
        .any(|i| i == CYBERSTRIKE);
    let installed = agent
        .as_ref()
        .is_some_and(|a| registry::resolve_binary(&a.spec).is_ok());
    let mut rows = vec![
        HarnessRow {
            id: "opencyber".into(),
            name: "OpenCyber (MCP)",
            license: "see upstream",
            status: mcp_status(oc),
            enabled: oc.0,
            cap: cap("opencyber"),
            warning: None,
            breaker_open: guard.breaker_open("opencyber"),
        },
        HarnessRow {
            id: "claude-bug-bounty".into(),
            name: "claude-bug-bounty (MCP)",
            license: "MIT",
            status: mcp_status(bb),
            enabled: bb.0,
            cap: cap("claude-bug-bounty"),
            warning: None,
            breaker_open: guard.breaker_open("claude-bug-bounty"),
        },
    ];
    if let Some(a) = agent {
        let status = match (cs_on, installed) {
            (false, _) => "off",
            (true, true) => "on (agent list); permission prompts go to you",
            (true, false) => "on, but `cyberstrike` is not installed",
        };
        rows.push(HarnessRow {
            id: CYBERSTRIKE.into(),
            name: "CyberStrike (ACP)",
            license: a.license,
            status: status.into(),
            enabled: cs_on,
            cap: "none: not guarded".into(),
            warning: Some(external::SCOPE_WARNING),
            breaker_open: false,
        });
    }
    rows
}

fn evidence_rows(workspace: &Path, id: &str) -> Vec<String> {
    evidence::recent(workspace, id, EVIDENCE_ROWS)
        .iter()
        .map(|r| {
            let f = |k: &str| r[k].as_str().unwrap_or("").to_string();
            let time: String = f("timestamp").chars().take(19).collect();
            format!(
                "{time}  {:<17} {:<8} {}",
                f("harness"),
                f("outcome"),
                f("tool")
            )
        })
        .collect()
}

/// Blocking: runs the action, then reads everything the section shows.
pub fn run(
    engine: Arc<Sentient>,
    workspace: PathBuf,
    action: HuntAction,
) -> Result<HuntSnapshot, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("runtime: {e}"))?;
    let message = rt.block_on(apply(&engine, action));
    let (scope, id) = scope_view(&engine, &workspace);
    let key = workspace
        .canonicalize()
        .unwrap_or_else(|_| workspace.clone());
    let queue = engine
        .opencyber_guard()
        .pending()
        .into_iter()
        .filter(|p| p.workspace() == key)
        .map(|p| QueuedCall {
            id: p.id,
            harness: p.harness,
            tool: p.tool,
            tier: p.tier.to_string(),
            summary: p.summary,
        });
    Ok(HuntSnapshot {
        harnesses: harness_rows(&engine, &rt, &workspace),
        evidence: evidence_rows(&workspace, &id),
        queue: queue.collect(),
        scope,
        message,
        workspace,
    })
}
