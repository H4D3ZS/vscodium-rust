//! Data and background work behind the OpenCyber tab. No UI code here.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use vscode_rust_app::ai_engine::Sentient;
use vscode_rust_app::domain::security::opencyber::{docker, engagement, evidence};

const EVIDENCE_ROWS: usize = 20;

#[derive(Clone, Debug)]
pub enum Action {
    Refresh,
    CreateTemplate,
    /// Carries the digest of the version on screen.
    Approve(String),
    Revoke,
    SetEnabled(bool),
}

#[derive(Clone, Debug)]
pub struct EngagementView {
    pub program: String,
    pub id: String,
    pub authorized: bool,
    pub in_scope: Vec<String>,
    pub out_of_scope: Vec<String>,
    pub digest: String,
    pub approved: bool,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub workspace: PathBuf,
    pub engagement: Result<EngagementView, String>,
    pub enabled: bool,
    pub connected: bool,
    pub docker: docker::ContainerStatus,
    pub evidence: Vec<String>,
    /// Outcome of the last action, if it had something to say.
    pub message: String,
}

async fn apply(engine: &Sentient, workspace: &Path, action: Action) -> String {
    let guard = engine.opencyber_guard();
    let outcome = match action {
        Action::Refresh => return String::new(),
        Action::CreateTemplate => engagement::write_template(workspace)
            .map(|p| format!("Created {}. Fill it in, then Refresh.", p.display()))
            .map_err(|e| e.to_string()),
        Action::Approve(digest) => guard
            .approve(workspace, &digest)
            .map(|()| "Approved for this session.".to_string()),
        Action::Revoke => {
            guard.revoke(workspace);
            Ok("Approval revoked.".to_string())
        }
        Action::SetEnabled(on) => engine
            .set_opencyber_enabled(on)
            .await
            .map(|()| {
                if on {
                    "OpenCyber connected."
                } else {
                    "OpenCyber disabled."
                }
                .to_string()
            })
            .map_err(|e| format!("{e:#}")),
    };
    outcome.unwrap_or_else(|e| e)
}

fn engagement_view(engine: &Sentient, workspace: &Path) -> Result<EngagementView, String> {
    let loaded = engagement::load(workspace)?;
    let approved = engine
        .opencyber_guard()
        .is_approved(workspace, &loaded.digest);
    let e = loaded.engagement;
    Ok(EngagementView {
        program: e.program,
        id: e.engagement_id,
        authorized: e.authorized,
        in_scope: e.in_scope,
        out_of_scope: e.out_of_scope,
        digest: loaded.digest,
        approved,
    })
}

fn evidence_rows(workspace: &Path, engagement_id: &str) -> Vec<String> {
    evidence::recent(workspace, engagement_id, EVIDENCE_ROWS)
        .iter()
        .map(|r| {
            let field = |key: &str| r[key].as_str().unwrap_or("").to_string();
            let tool = r["arguments"]["tool"]
                .as_str()
                .map_or_else(|| field("tool"), String::from);
            let time: String = field("timestamp").chars().take(19).collect();
            format!("{time}  {:<8} {tool}", field("outcome"))
        })
        .collect()
}

/// Blocking: runs the action, then reads everything the tab shows.
pub fn run(engine: Arc<Sentient>, workspace: PathBuf, action: Action) -> Result<Snapshot, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("runtime: {e}"))?;
    let (message, (enabled, connected)) = runtime.block_on(async {
        let message = apply(&engine, &workspace, action).await;
        (message, engine.opencyber_server_state().await)
    });
    let engagement = engagement_view(&engine, &workspace);
    let id = engagement
        .as_ref()
        .map(|e| e.id.clone())
        .unwrap_or_default();
    Ok(Snapshot {
        evidence: evidence_rows(&workspace, &id),
        engagement,
        enabled,
        connected,
        docker: docker::probe(),
        message,
        workspace,
    })
}
