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
mod snapshot;
mod workflow;

pub use github::{Artifact, GithubClient, WorkflowRun, GITHUB_API};
pub use slug::{parse_remote_url, RepoSlug};
pub use snapshot::origin_url;
pub use workflow::{generate_ios_workflow, ARTIFACT_NAME, WORKFLOW_PATH};

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, Result};

use super::frameworks::MobileFramework;

/// The workflow file name dispatched for cloud builds.
const WORKFLOW_FILE: &str = "ios-build.yml";

fn cleanup_snapshot(
    root: &Path,
    slug: &RepoSlug,
    token: &str,
    snap: &snapshot::Snapshot,
    on_status: &mut impl FnMut(String),
) {
    if let Err(e) = snapshot::delete_snapshot(root, slug, token, snap) {
        on_status(format!("(warning) could not delete snapshot ref: {e}"));
    }
}

/// Run a full cloud iOS build: ensure the workflow, snapshot the working tree to
/// a hidden ref, dispatch the workflow, poll the run to completion, and download
/// the IPA to `dist/`. Streams human-readable progress via `on_status`.
///
/// Async; intended to run on a dedicated thread (the IDE drives it off the UI
/// thread). Requires a GitHub token with `repo` + `actions` scope.
pub async fn run_cloud_build(
    root: &Path,
    framework: MobileFramework,
    slug: RepoSlug,
    token: String,
    mut on_status: impl FnMut(String),
) -> Result<PathBuf> {
    on_status("Preparing iOS build workflow…".to_string());
    let (_path, created) = ensure_workflow(root, framework)?;
    if created {
        on_status(
            "Created .github/workflows/ios-build.yml — commit it to your default branch once so dispatch registers."
                .to_string(),
        );
    }

    let client = GithubClient::new(token.clone(), slug.clone());

    on_status("Snapshotting working tree…".to_string());
    let snap = snapshot::push_snapshot(root, &slug, &token)?;
    on_status(format!("Pushed snapshot to {}", snap.branch));

    on_status("Dispatching workflow…".to_string());
    if let Err(e) = client
        .dispatch_build(WORKFLOW_FILE, &snap.branch, &snap.branch)
        .await
    {
        cleanup_snapshot(root, &slug, &token, &snap, &mut on_status);
        return Err(anyhow!(
            "{e}\nIf this says the workflow does not exist, commit .github/workflows/ios-build.yml to your default branch first."
        ));
    }

    on_status("Waiting for the runner to start…".to_string());
    let mut run_id = None;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_secs(3)).await;
        if let Ok(Some(run)) = client.latest_run(WORKFLOW_FILE).await {
            if run.head_sha.as_deref() == Some(snap.commit.as_str()) {
                run_id = Some(run.id);
                break;
            }
        }
    }
    let run_id = match run_id {
        Some(id) => id,
        None => {
            cleanup_snapshot(root, &slug, &token, &snap, &mut on_status);
            return Err(anyhow!("timed out waiting for the workflow run to appear"));
        }
    };

    let final_run = loop {
        tokio::time::sleep(Duration::from_secs(10)).await;
        let run = client.run(run_id).await?;
        on_status(format!(
            "Build status: {}",
            run.status.clone().unwrap_or_default()
        ));
        if run.is_completed() {
            break run;
        }
    };

    if !final_run.succeeded() {
        cleanup_snapshot(root, &slug, &token, &snap, &mut on_status);
        return Err(anyhow!(
            "cloud build did not succeed ({})",
            final_run.conclusion.unwrap_or_default()
        ));
    }

    on_status("Downloading IPA…".to_string());
    let artifact = client
        .run_artifacts(run_id)
        .await?
        .into_iter()
        .find(|a| a.name == ARTIFACT_NAME)
        .ok_or_else(|| anyhow!("build succeeded but produced no '{ARTIFACT_NAME}' artifact"))?;
    let dest = root.join("dist").join("ios-ipa.zip");
    client.download_artifact(&artifact, &dest).await?;

    cleanup_snapshot(root, &slug, &token, &snap, &mut on_status);
    on_status(format!("✓ IPA downloaded to {}", dest.display()));
    Ok(dest)
}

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
