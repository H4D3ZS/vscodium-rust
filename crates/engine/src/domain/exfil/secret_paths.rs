//! Deny-list of credential files for agent reads.
//!
//! A match is never auto-allowed: [`authorize_read`] asks the approval hook for
//! that exact path and refuses when there is no approval.

use std::path::Path;

use anyhow::{bail, Result};

use super::approval::{self, ApprovalHook, ApprovalKind};

/// Directory names whose whole subtree is secret.
const SECRET_DIRS: &[&str] = &[".ssh", ".aws", ".gnupg", ".kube", ".docker", "Keychains"];
const SECRET_FILES: &[&str] = &[
    "api_keys.json",
    "auth.json",
    "credentials",
    "credentials.json",
    ".netrc",
    ".npmrc",
    ".pypirc",
    ".git-credentials",
    "secrets.json",
    "secrets.yaml",
    "secrets.yml",
    "login.keychain",
    "login.keychain-db",
];
const SECRET_EXTS: &[&str] = &[
    "pem",
    "key",
    "p12",
    "pfx",
    "keychain",
    "keychain-db",
    "jks",
    "kdbx",
];

/// True when `path` looks like a credential store. Case-insensitive; judged on
/// the path text, so it also covers files that do not exist yet.
pub fn is_secret_path(path: &Path) -> bool {
    let comps: Vec<String> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect();
    let Some(name) = comps.last().map(|n| n.to_ascii_lowercase()) else {
        return false;
    };
    if comps[..comps.len() - 1]
        .iter()
        .any(|d| SECRET_DIRS.iter().any(|s| s.eq_ignore_ascii_case(d)))
    {
        return true;
    }
    if name == ".env" || name.starts_with(".env.") || name.ends_with(".env") {
        return !matches!(
            name.as_str(),
            ".env.example" | ".env.sample" | ".env.template"
        );
    }
    if name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_ecdsa")
        || name.starts_with("id_dsa")
    {
        return !name.ends_with(".pub");
    }
    if SECRET_FILES.contains(&name.as_str()) {
        return true;
    }
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| SECRET_EXTS.contains(&ext))
}

/// Gate for a read. Ok for ordinary paths; for secret paths requires approval.
/// `approver` overrides the global hook (tests, nested callers).
pub async fn authorize_read(path: &Path, approver: Option<&dyn ApprovalHook>) -> Result<()> {
    if !is_secret_path(path) {
        return Ok(());
    }
    let subject = path.to_string_lossy();
    let detail = format!("the agent wants to read a credential file: {subject}");
    let ok = match approver {
        Some(a) => a.approve(ApprovalKind::SecretPath, &subject, &detail).await,
        None => approval::request(ApprovalKind::SecretPath, &subject, &detail).await,
    };
    if !ok {
        bail!(
            "approval required: {subject} is a credential file and is not readable by the agent without explicit approval ({})",
            approval::why_denied()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::exfil::approval::FixedHook;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn credential_paths_match_and_normal_files_do_not() {
        for p in [
            ".env",
            "app/.env.local",
            "prod.env",
            "/h/.ssh/config",
            "/h/.aws/credentials",
            "k.pem",
            "tls/server.key",
            "id_rsa",
            "id_ed25519",
            "/c/api_keys.json",
            "/L/Keychains/login.keychain-db",
            "ID_RSA",
            "a/.AWS/x",
        ] {
            assert!(is_secret_path(Path::new(p)), "{p}");
        }
        for p in [
            ".env.example",
            "id_rsa.pub",
            "src/main.rs",
            "environment.rs",
            "keys.rs",
            "README.md",
            "monkey.txt",
        ] {
            assert!(!is_secret_path(Path::new(p)), "{p}");
        }
    }

    #[tokio::test]
    async fn env_read_requires_approval_and_is_denied_without_it() {
        let deny = FixedHook(false, AtomicUsize::new(0));
        let err = authorize_read(Path::new("/proj/.env"), Some(&deny))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("approval required"));
        assert_eq!(deny.1.load(Ordering::SeqCst), 1);
        let allow = FixedHook(true, AtomicUsize::new(0));
        authorize_read(Path::new("/proj/.env"), Some(&allow))
            .await
            .unwrap();
        // Ordinary files never prompt.
        authorize_read(Path::new("/proj/src/lib.rs"), Some(&deny))
            .await
            .unwrap();
        assert_eq!(deny.1.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn no_hook_means_denied() {
        // Global hook is unset in unit tests: fail closed.
        assert!(authorize_read(Path::new("/p/server.pem"), None)
            .await
            .is_err());
    }
}
