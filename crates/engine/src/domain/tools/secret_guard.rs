//! Path validation with the credential-file deny-list.
//!
//! `validate_path` (sync, used by every file tool) refuses secret paths that
//! have not been approved. `validate_read_path` (async, used by the read tools)
//! asks the approval hook first, so an approved read goes through and a denied
//! one fails with an "approval required" error.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};

use super::registry::AiTools;
use crate::domain::exfil::approval::{self, ApprovalKind};
use crate::domain::exfil::secret_paths::{authorize_read, is_secret_path};

/// Sync gate: credential files fail unless already approved.
pub(crate) fn deny_unapproved(paths: &[&Path]) -> Result<()> {
    for p in paths {
        if is_secret_path(p)
            && !approval::is_granted(ApprovalKind::SecretPath, &p.to_string_lossy())
        {
            return Err(anyhow!(
                "approval required: {} is a credential file; read it through an approved read",
                p.display()
            ));
        }
    }
    Ok(())
}

impl AiTools {
    /// Workspace-confined path; credential files need prior approval.
    pub(crate) fn validate_path(&self, root: &Path, path_str: &str) -> Result<PathBuf> {
        let canon = self.validate_path_core(root, path_str)?;
        deny_unapproved(&[&canon, &root.join(path_str)])?;
        Ok(canon)
    }

    /// Like [`validate_path`], but prompts for approval on credential files.
    pub(crate) async fn validate_read_path(&self, root: &Path, path_str: &str) -> Result<PathBuf> {
        let canon = self.validate_path_core(root, path_str)?;
        authorize_read(&canon, None).await?;
        authorize_read(&root.join(path_str), None).await?;
        Ok(canon)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::exfil::approval::grant;

    #[tokio::test]
    async fn env_read_is_refused_until_approved() {
        let env = Path::new("/proj-secret-guard/.env");
        // Sync gate used by every file tool.
        let err = deny_unapproved(&[env]).unwrap_err();
        assert!(err.to_string().contains("approval required"), "{err}");
        // The async read path with no hook registered fails closed.
        assert!(authorize_read(env, None).await.is_err());
        // Ordinary files are unaffected.
        assert!(deny_unapproved(&[Path::new("/proj-secret-guard/a.txt")]).is_ok());
        // After an explicit grant for that exact path, the read passes.
        grant(ApprovalKind::SecretPath, "/proj-secret-guard/.env");
        assert!(deny_unapproved(&[env]).is_ok());
        assert!(authorize_read(env, None).await.is_ok());
    }
}
