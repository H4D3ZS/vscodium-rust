//! OpenCyber's view of the shared [`Guard`]: its own per-tool rules (policy.rs)
//! plugged into the common engagement, approval, tier, rate-limit and
//! circuit-breaker checks.

use super::engagement::LoadedEngagement;
use super::policy;
use crate::domain::security::scope::{Guard, HarnessPolicy, Reviewed};
use serde_json::Value;
use std::future::Future;
use std::ops::Deref;
use std::path::Path;

pub const HARNESS_ID: &str = "opencyber";

pub struct OpenCyberPolicy;

impl HarnessPolicy for OpenCyberPolicy {
    fn id(&self) -> &'static str {
        HARNESS_ID
    }

    fn label(&self) -> &'static str {
        "OpenCyber"
    }

    fn review(
        &self,
        loaded: &LoadedEngagement,
        tool: &str,
        args: Value,
    ) -> Result<Reviewed, String> {
        let args = policy::apply(loaded, tool, args)?;
        Ok(Reviewed {
            tier: policy::tier_of(tool, &args),
            targets: policy::targets_of(&args),
            args,
        })
    }
}

/// The registry's guard. It derefs to the shared [`Guard`], so approvals, the
/// approval queue and breakers are the same ones every other harness uses.
#[derive(Default)]
pub struct ScopeGuard(Guard);

impl Deref for ScopeGuard {
    type Target = Guard;
    fn deref(&self) -> &Guard {
        &self.0
    }
}

impl ScopeGuard {
    /// Returns the arguments that may be sent to the server, or why not.
    pub fn authorize(
        &self,
        loaded: &Result<LoadedEngagement, String>,
        workspace: &Path,
        tool: &str,
        args: Value,
    ) -> Result<Value, String> {
        let reviewed = self
            .0
            .authorize(&OpenCyberPolicy, loaded, workspace, tool, args);
        reviewed.map(|r| r.args)
    }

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
        self.0
            .run(&OpenCyberPolicy, workspace, tool, args, send)
            .await
    }
}
