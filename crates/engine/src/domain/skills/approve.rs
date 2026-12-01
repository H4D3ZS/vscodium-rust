//! Interactive approval of a workspace skill, via the shared approval hook.

use std::path::Path;

use anyhow::{anyhow, Result};

use super::trust::SkillTrust;
use crate::domain::exfil::approval::{self, ApprovalKind};

/// Ask the user to approve the skill's content hash; load it on yes.
pub async fn approve_and_load(
    root: &Path,
    name: &str,
    hash: &str,
) -> Result<(String, Option<Vec<String>>)> {
    let detail = format!(
        "workspace skill '{name}' ({}) wants to steer the agent",
        &hash[..12.min(hash.len())]
    );
    if !approval::request(ApprovalKind::WorkspaceSkill, hash, &detail).await {
        return Err(anyhow!(
            "approval required: workspace skill '{name}' is not approved ({})",
            approval::why_denied()
        ));
    }
    let mut trust = SkillTrust::default_store();
    trust
        .approve(hash)
        .map_err(|e| anyhow!("could not record skill approval: {e}"))?;
    super::load_body_with(root, name, &trust)
        .map_err(|_| anyhow!("skill '{name}' changed while being approved"))
}

/// `use_skill` lookup: approved workspace skill, else the lock-verified
/// bundled catalog. An unapproved workspace skill triggers the approval hook.
pub async fn load_for_use(
    root: &Path,
    name: &str,
) -> Result<Option<(String, Option<Vec<String>>)>> {
    match super::load_body_with(root, name, &SkillTrust::default_store()) {
        Ok(found) => Ok(Some(found)),
        Err(super::SkillError::NeedsApproval { name: n, hash }) => {
            Ok(Some(approve_and_load(root, &n, &hash).await?))
        }
        Err(super::SkillError::NotFound) => Ok(crate::hermes_skills::load_skill(name)),
    }
}
