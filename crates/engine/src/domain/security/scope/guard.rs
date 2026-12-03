//! The authorization gate in front of every harness tool call.
//!
//! `authorized = true` in the engagement file is not enough: the agent can
//! write files. The operator also approves the file's digest from the UI
//! (see [`super::approval`]). On top of that every call is checked, in order,
//! against: the harness's own review (scope, allowed arguments), the circuit
//! breaker, the tier cap, a per-call approval for destructive-manual calls,
//! and a per-target rate limit.

use super::approval::{fingerprint, Approvals, PendingCall};
use super::engagement::{self, LoadedEngagement};
use super::evidence;
use super::limits::{Breakers, RateLimiter, DEFAULT_BREAKER_THRESHOLD};
use super::tier::{is_credential_attack, Tier};
use serde_json::Value;
use std::future::Future;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

/// What a harness's review of one call produced.
#[derive(Debug, Clone)]
pub struct Reviewed {
    /// Arguments that may be sent to the server.
    pub args: Value,
    pub tier: Tier,
    /// Hosts the call touches, for rate limiting.
    pub targets: Vec<String>,
}

/// One harness's rules. Deny by default: return `Err` for anything unknown.
pub trait HarnessPolicy: Send + Sync {
    fn id(&self) -> &'static str;
    /// Display name used in refusal messages.
    fn label(&self) -> &'static str;
    fn review(
        &self,
        loaded: &LoadedEngagement,
        tool: &str,
        args: Value,
    ) -> Result<Reviewed, String>;
}

#[derive(Default)]
struct State {
    approvals: Approvals,
    limiter: RateLimiter,
    breakers: Breakers,
}

#[derive(Default)]
pub struct Guard {
    state: Mutex<State>,
}

impl Guard {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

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
        self.state()
            .approvals
            .approve_engagement(workspace, &loaded.digest);
        Ok(())
    }

    pub fn revoke(&self, workspace: &Path) {
        self.state().approvals.revoke(workspace);
    }

    pub fn is_approved(&self, workspace: &Path, digest: &str) -> bool {
        self.state().approvals.is_approved(workspace, digest)
    }

    pub fn pending(&self) -> Vec<PendingCall> {
        self.state().approvals.pending()
    }

    /// Operator decision on a queued destructive-manual call.
    pub fn decide(&self, id: u64, allow: bool) -> bool {
        self.state().approvals.decide(id, allow)
    }

    pub fn reset_breaker(&self, harness: &str) {
        self.state().breakers.reset(harness);
    }

    pub fn breaker_open(&self, harness: &str) -> bool {
        self.state().breakers.is_open(harness, Instant::now())
    }

    pub fn authorize(
        &self,
        policy: &dyn HarnessPolicy,
        loaded: &Result<LoadedEngagement, String>,
        workspace: &Path,
        tool: &str,
        args: Value,
    ) -> Result<Reviewed, String> {
        self.authorize_at(policy, loaded, workspace, tool, args, Instant::now())
    }

    pub fn authorize_at(
        &self,
        policy: &dyn HarnessPolicy,
        loaded: &Result<LoadedEngagement, String>,
        workspace: &Path,
        tool: &str,
        args: Value,
        now: Instant,
    ) -> Result<Reviewed, String> {
        let loaded = loaded.as_ref().map_err(Clone::clone)?;
        if !loaded.engagement.authorized {
            return Err("the engagement is not acknowledged (`authorized = false`)".into());
        }
        let harness = policy.id();
        let mut st = self.state();
        if !loaded.trusted && !st.approvals.is_approved(workspace, &loaded.digest) {
            return Err(
                "the user has not approved this engagement file in the Hunting \
                        panel (any edit revokes approval)"
                    .into(),
            );
        }
        let mut reviewed = policy.review(loaded, tool, args)?;
        if is_credential_attack(tool) {
            reviewed.tier = Tier::DestructiveManual;
        }
        st.breakers.check(harness, now)?;
        let tier = reviewed.tier;
        let fp = fingerprint(workspace, &loaded.digest, harness, tool, &reviewed.args);
        if tier.needs_call_approval() {
            if !st.approvals.has_grant(&fp) {
                let reason = "destructive-manual: needs your approval for this exact call";
                let id = st.approvals.enqueue(
                    workspace,
                    fp,
                    (harness, tool, tier),
                    reason,
                    &reviewed.args,
                );
                return Err(format!(
                    "'{tool}' is {tier} and was queued for the user (approval #{id}). \
                     Ask them to approve it in the Hunting panel, then repeat the identical call."
                ));
            }
        } else if tier > loaded.engagement.cap_for(harness) {
            let cap = loaded.engagement.cap_for(harness);
            return Err(format!(
                "'{tool}' is {tier}, above this engagement's {cap} cap for {harness}"
            ));
        }
        let per_minute = loaded
            .engagement
            .rate_limit_per_min
            .unwrap_or(tier.default_rate_per_min());
        for target in &reviewed.targets {
            st.limiter.check(target, per_minute, now)?;
        }
        if tier.needs_call_approval() {
            st.approvals.take_grant(&fp);
        }
        Ok(reviewed)
    }

    /// Authorize, forward to `send`, and persist the outcome as evidence.
    /// `send` is never invoked for a refused call.
    pub async fn run<F, Fut>(
        &self,
        policy: &dyn HarnessPolicy,
        workspace: Option<&Path>,
        tool: &str,
        args: Value,
        send: F,
    ) -> anyhow::Result<Value>
    where
        F: FnOnce(Value) -> Fut,
        Fut: Future<Output = anyhow::Result<Value>>,
    {
        let (harness, label) = (policy.id(), policy.label());
        let Some(workspace) = workspace.filter(|w| w.is_absolute() && w.is_dir()) else {
            anyhow::bail!("{label} guard refused '{tool}': no workspace is open");
        };
        let loaded = engagement::load(workspace);
        let id = loaded
            .as_ref()
            .map(|l| l.engagement.engagement_id.clone())
            .unwrap_or_default();
        let reviewed = match self.authorize(policy, &loaded, workspace, tool, args.clone()) {
            Ok(reviewed) => reviewed,
            Err(why) => {
                let note = Value::String(why.clone());
                evidence::record_as(harness, workspace, &id, tool, "refused", &args, &note);
                anyhow::bail!("{label} guard refused '{tool}': {why}");
            }
        };
        let cleared = reviewed.args;
        let result = send(cleared.clone()).await;
        let (outcome, body) = match &result {
            Ok(value) => (evidence::outcome_of(value), evidence::envelope_of(value)),
            Err(e) => ("transport_error", Value::String(e.to_string())),
        };
        let threshold = loaded
            .as_ref()
            .ok()
            .and_then(|l| l.engagement.breaker_threshold)
            .unwrap_or(DEFAULT_BREAKER_THRESHOLD);
        self.state()
            .breakers
            .record(harness, outcome == "ok", threshold, Instant::now());
        let saved = evidence::record_as(harness, workspace, &id, tool, outcome, &cleared, &body);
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
