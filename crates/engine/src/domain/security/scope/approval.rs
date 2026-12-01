//! Operator approvals. Both kinds live only in process memory, so no file or
//! shell tool the agent can reach is able to forge them.
//!
//! * Engagement approval: pinned to the digest of the engagement file, so any
//!   edit invalidates it.
//! * Per-call approval: a destructive-manual call is queued; the operator
//!   allows that exact call once (workspace + file digest + tool + arguments).

use super::redact::redact;
use super::tier::Tier;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const MAX_PENDING: usize = 50;
const MAX_SUMMARY: usize = 400;

#[derive(Debug, Clone)]
pub struct PendingCall {
    pub id: u64,
    pub harness: String,
    pub tool: String,
    pub tier: Tier,
    pub reason: String,
    /// Redacted, truncated arguments.
    pub summary: String,
    workspace: PathBuf,
    fingerprint: String,
}

impl PendingCall {
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }
}

#[derive(Default)]
pub struct Approvals {
    engagements: HashMap<PathBuf, String>,
    pending: Vec<PendingCall>,
    grants: HashSet<String>,
    next_id: u64,
}

pub fn workspace_key(workspace: &Path) -> PathBuf {
    workspace
        .canonicalize()
        .unwrap_or_else(|_| workspace.to_path_buf())
}

/// Identifies one exact call under one exact engagement file.
pub fn fingerprint(
    workspace: &Path,
    digest: &str,
    harness: &str,
    tool: &str,
    args: &Value,
) -> String {
    let text = format!(
        "{}\n{digest}\n{harness}\n{tool}\n{args}",
        workspace_key(workspace).display()
    );
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

impl Approvals {
    pub fn approve_engagement(&mut self, workspace: &Path, digest: &str) {
        self.engagements
            .insert(workspace_key(workspace), digest.to_string());
    }

    /// Revoking also drops queued and granted calls for that workspace.
    pub fn revoke(&mut self, workspace: &Path) {
        let key = workspace_key(workspace);
        self.engagements.remove(&key);
        self.pending.retain(|p| p.workspace != key);
        self.grants.clear();
    }

    pub fn is_approved(&self, workspace: &Path, digest: &str) -> bool {
        let found = self.engagements.get(&workspace_key(workspace));
        found.is_some_and(|d| d == digest)
    }

    pub fn has_grant(&self, fingerprint: &str) -> bool {
        self.grants.contains(fingerprint)
    }

    /// Consumes a grant: an approved call can be made exactly once.
    pub fn take_grant(&mut self, fingerprint: &str) -> bool {
        self.grants.remove(fingerprint)
    }

    /// Queues a call for the operator (deduplicated). Returns its id.
    pub fn enqueue(
        &mut self,
        workspace: &Path,
        fp: String,
        (harness, tool, tier): (&str, &str, Tier),
        reason: &str,
        args: &Value,
    ) -> u64 {
        if let Some(existing) = self.pending.iter().find(|p| p.fingerprint == fp) {
            return existing.id;
        }
        if self.pending.len() >= MAX_PENDING {
            self.pending.remove(0);
        }
        self.next_id += 1;
        let mut summary = redact(args).to_string();
        if summary.len() > MAX_SUMMARY {
            let end = (0..=MAX_SUMMARY)
                .rev()
                .find(|i| summary.is_char_boundary(*i))
                .unwrap_or(0);
            summary.truncate(end);
            summary.push_str("...");
        }
        self.pending.push(PendingCall {
            id: self.next_id,
            harness: harness.into(),
            tool: tool.into(),
            tier,
            reason: reason.into(),
            summary,
            workspace: workspace_key(workspace),
            fingerprint: fp,
        });
        self.next_id
    }

    /// Operator decision. Allow turns the queued call into a one-shot grant.
    pub fn decide(&mut self, id: u64, allow: bool) -> bool {
        let Some(at) = self.pending.iter().position(|p| p.id == id) else {
            return false;
        };
        let call = self.pending.remove(at);
        if allow {
            self.grants.insert(call.fingerprint);
        }
        true
    }

    pub fn pending(&self) -> Vec<PendingCall> {
        self.pending.clone()
    }
}
