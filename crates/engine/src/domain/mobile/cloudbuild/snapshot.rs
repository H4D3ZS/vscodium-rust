//! Snapshot the working tree to a throwaway remote ref for a cloud build.
//!
//! A cloud build should build *what is on disk* — including uncommitted and
//! untracked files (but honoring `.gitignore`), without creating a branch or
//! committing on the user's behalf. We do that by writing the current working
//! tree into a temporary index, creating a commit object from it (parented on
//! HEAD), and pushing just that commit to a hidden ref. The ref is deleted when
//! the build finishes.
//!
//! The push authenticates with the GitHub token (in the URL) so it never prompts
//! an interactive credential dialog; the token is redacted from any surfaced
//! git output.

use std::path::Path;
use std::process::Command;

use anyhow::{anyhow, Result};

use super::slug::RepoSlug;

/// A pushed snapshot: the hidden branch it lives on and the commit it points to.
pub struct Snapshot {
    pub branch: String,
    pub commit: String,
}

/// A unique hidden branch name for a snapshot.
pub fn snapshot_branch_name() -> String {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("vscodium-cloud-build/{ts}")
}

/// Replace a token wherever it appears so it never reaches logs/UI.
pub fn redact(text: &str, token: &str) -> String {
    if token.is_empty() {
        text.to_string()
    } else {
        text.replace(token, "***")
    }
}

fn git(root: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> Result<String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root).args(args);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(anyhow!(
            "git {}: {}",
            args.first().copied().unwrap_or(""),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Create a commit object capturing the entire working tree (tracked +
/// untracked, minus `.gitignore`) without touching the user's index, branch, or
/// working state. Returns the commit SHA.
pub fn create_snapshot_commit(root: &Path) -> Result<String> {
    // A temp index so the user's staged state is untouched.
    let tmp_index = std::env::temp_dir().join(format!(
        "vscodium-snap-index-{}",
        std::process::id()
    ));
    let idx = tmp_index.to_string_lossy().to_string();
    let env = [("GIT_INDEX_FILE", idx.as_str())];

    let result = (|| {
        git(root, &["read-tree", "HEAD"], &env)?;
        git(root, &["add", "-A"], &env)?; // honors .gitignore
        let tree = git(root, &["write-tree"], &env)?;
        let parent = git(root, &["rev-parse", "HEAD"], &[])?;
        git(
            root,
            &[
                "commit-tree",
                &tree,
                "-p",
                &parent,
                "-m",
                "vscodium cloud-build snapshot (throwaway)",
            ],
            &env,
        )
    })();

    let _ = std::fs::remove_file(&tmp_index);
    result
}

fn authed_remote(slug: &RepoSlug, token: &str) -> String {
    format!(
        "https://x-access-token:{token}@github.com/{}/{}.git",
        slug.owner, slug.repo
    )
}

/// Snapshot the working tree and push it to a hidden ref. The returned
/// [`Snapshot`] must be cleaned up with [`delete_snapshot`] when done.
pub fn push_snapshot(root: &Path, slug: &RepoSlug, token: &str) -> Result<Snapshot> {
    let commit = create_snapshot_commit(root)?;
    let branch = snapshot_branch_name();
    let remote = authed_remote(slug, token);
    let refspec = format!("{commit}:refs/heads/{branch}");
    git(root, &["push", &remote, &refspec], &[]).map_err(|e| anyhow!(redact(&e.to_string(), token)))?;
    Ok(Snapshot { branch, commit })
}

/// Delete the hidden snapshot ref from the remote.
pub fn delete_snapshot(root: &Path, slug: &RepoSlug, token: &str, snap: &Snapshot) -> Result<()> {
    let remote = authed_remote(slug, token);
    let refspec = format!(":refs/heads/{}", snap.branch);
    git(root, &["push", &remote, &refspec], &[])
        .map(|_| ())
        .map_err(|e| anyhow!(redact(&e.to_string(), token)))
}

/// Read the `origin` remote URL for slug parsing.
pub fn origin_url(root: &Path) -> Result<String> {
    git(root, &["remote", "get-url", "origin"], &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_names_are_unique_and_namespaced() {
        let a = snapshot_branch_name();
        assert!(a.starts_with("vscodium-cloud-build/"));
        std::thread::sleep(std::time::Duration::from_millis(2));
        let b = snapshot_branch_name();
        assert_ne!(a, b);
    }

    #[test]
    fn redact_hides_the_token() {
        let line = "fatal: could not read from https://x-access-token:ghp_secret@github.com/x/y";
        let red = redact(line, "ghp_secret");
        assert!(!red.contains("ghp_secret"));
        assert!(red.contains("***"));
    }

    #[test]
    fn redact_noop_on_empty_token() {
        assert_eq!(redact("plain text", ""), "plain text");
    }
}
