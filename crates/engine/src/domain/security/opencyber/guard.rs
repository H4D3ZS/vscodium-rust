//! Authorization gate in front of every OpenCyber MCP call.
//!
//! `authorized = true` in the file is not enough: the agent can write files.
//! The operator also approves the file's digest from the UI. That approval
//! lives only in process memory, so no file or shell tool can forge it, and
//! any edit to the file invalidates it.

use super::engagement::{self, LoadedEngagement};
use super::{evidence, policy};
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Default)]
pub struct ScopeGuard {
    /// Canonical workspace path -> approved engagement-file digest.
    approvals: Mutex<HashMap<PathBuf, String>>,
}

fn key(workspace: &Path) -> PathBuf {
    workspace
        .canonicalize()
        .unwrap_or_else(|_| workspace.to_path_buf())
}

impl ScopeGuard {
    /// Operator action. `shown_digest` is the version the operator was looking
    /// at, so a file swapped after rendering cannot be approved.
    pub fn approve(&self, workspace: &Path, shown_digest: &str) -> Result<(), String> {
        let loaded = engagement::load(workspace)?;
        if !loaded.engagement.authorized {
            return Err("set `authorized = true` in the engagement file first".into());
        }
        if loaded.digest != shown_digest {
            return Err("the engagement file changed: refresh and review it again".into());
        }
        let mut approvals = self.approvals.lock().unwrap_or_else(|e| e.into_inner());
        approvals.insert(key(workspace), loaded.digest);
        Ok(())
    }

    pub fn revoke(&self, workspace: &Path) {
        let mut approvals = self.approvals.lock().unwrap_or_else(|e| e.into_inner());
        approvals.remove(&key(workspace));
    }

    pub fn is_approved(&self, workspace: &Path, digest: &str) -> bool {
        let approvals = self.approvals.lock().unwrap_or_else(|e| e.into_inner());
        approvals.get(&key(workspace)).is_some_and(|d| d == digest)
    }

    /// Returns the arguments that may be sent to the server, or why not.
    pub fn authorize(
        &self,
        loaded: &Result<LoadedEngagement, String>,
        workspace: &Path,
        tool: &str,
        args: Value,
    ) -> Result<Value, String> {
        let loaded = loaded.as_ref().map_err(Clone::clone)?;
        if !loaded.engagement.authorized {
            return Err("the engagement is not acknowledged (`authorized = false`)".into());
        }
        if !self.is_approved(workspace, &loaded.digest) {
            return Err(
                "the user has not approved this engagement file in the OpenCyber \
                        panel (any edit revokes approval)"
                    .into(),
            );
        }
        policy::apply(loaded, tool, args)
    }

    /// Authorize, forward to `send`, and persist the outcome as evidence.
    /// `send` is never invoked for a refused call.
    pub async fn run<F, Fut>(
        &self,
        workspace: Option<&Path>,
        tool: &str,
        args: Value,
        send: F,
    ) -> anyhow::Result<Value>
    where
        F: FnOnce(Value) -> Fut,
        Fut: Future<Output = anyhow::Result<Value>>,
    {
        let Some(workspace) = workspace.filter(|w| w.is_absolute() && w.is_dir()) else {
            anyhow::bail!("OpenCyber guard refused '{tool}': no workspace is open");
        };
        let loaded = engagement::load(workspace);
        let id = loaded
            .as_ref()
            .map(|l| l.engagement.engagement_id.clone())
            .unwrap_or_default();
        let cleared = match self.authorize(&loaded, workspace, tool, args.clone()) {
            Ok(cleared) => cleared,
            Err(why) => {
                let note = Value::String(why.clone());
                evidence::record(workspace, &id, tool, "refused", &args, &note);
                anyhow::bail!("OpenCyber guard refused '{tool}': {why}");
            }
        };
        let result = send(cleared.clone()).await;
        let (outcome, body) = match &result {
            Ok(value) => (evidence::outcome_of(value), evidence::envelope_of(value)),
            Err(e) => ("transport_error", Value::String(e.to_string())),
        };
        let saved = evidence::record(workspace, &id, tool, outcome, &cleared, &body);
        result.map(|mut value| {
            if let (false, Some(object)) = (saved, value.as_object_mut()) {
                object.insert(
                    "evidence_warning".into(),
                    "result was NOT saved to disk".into(),
                );
            }
            value
        })
    }
}
