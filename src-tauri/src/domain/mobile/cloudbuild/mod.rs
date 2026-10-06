//! Cloud iOS build — compile an iOS app on a GitHub Actions macOS runner, with
//! no Mac on the developer's machine.
//!
//! Flow (the IDE drives it; the pure pieces live here):
//!   1. [`ensure_workflow`] writes `.github/workflows/ios-build.yml` for the
//!      detected framework, if it isn't present.
//!   2. (git) snapshot the working tree to a ref and push it — follow-up.
//!   3. [`GithubClient::dispatch_build`] fires the workflow for that ref.
//!   4. [`GithubClient::run`] polls until the run completes.
//!   5. [`GithubClient::run_artifacts`] + [`GithubClient::download_artifact`]
//!      fetch the unsigned IPA to `dist/`.
//!
//! The GitHub token comes from the secure credential store; the repo slug from
//! the workspace `origin` remote. Tauri-independent, pure logic + async HTTP.

mod github;
mod slug;
mod workflow;

pub use github::{Artifact, GithubClient, WorkflowRun, GITHUB_API};
pub use slug::{parse_remote_url, RepoSlug};
pub use workflow::{generate_ios_workflow, ARTIFACT_NAME, WORKFLOW_PATH};

use std::path::{Path, PathBuf};

use anyhow::Result;

use super::frameworks::MobileFramework;

/// Ensure the iOS build workflow exists in `root`. Returns the workflow path and
/// whether it was just created (so the caller can prompt to commit it).
pub fn ensure_workflow(root: &Path, framework: MobileFramework) -> Result<(PathBuf, bool)> {
    let path = root.join(WORKFLOW_PATH);
    if path.exists() {
        return Ok((path, false));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, generate_ios_workflow(framework))?;
    Ok((path, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_workflow_creates_then_is_idempotent() {
        let d = tempfile::tempdir().unwrap();
        let (path, created) = ensure_workflow(d.path(), MobileFramework::Flutter).unwrap();
        assert!(created, "first call creates it");
        assert!(path.exists());
        assert!(path.ends_with("ios-build.yml"));
        assert!(std::fs::read_to_string(&path).unwrap().contains("macos-14"));

        let (_, created_again) = ensure_workflow(d.path(), MobileFramework::Flutter).unwrap();
        assert!(!created_again, "second call leaves the existing file");
    }
}
