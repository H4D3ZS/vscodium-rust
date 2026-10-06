//! Minimal GitHub Actions REST client for the cloud-build flow: trigger the iOS
//! build workflow, poll its run, and download the resulting IPA artifact.

use std::path::Path;

use anyhow::{anyhow, Result};
use serde::Deserialize;

use super::slug::RepoSlug;

/// GitHub REST API base.
pub const GITHUB_API: &str = "https://api.github.com";

/// A workflow run (`GET …/actions/runs`).
#[derive(Debug, Clone, Deserialize)]
pub struct WorkflowRun {
    pub id: u64,
    /// `queued` | `in_progress` | `completed`.
    pub status: Option<String>,
    /// `success` | `failure` | `cancelled` | `null` while running.
    pub conclusion: Option<String>,
    pub html_url: Option<String>,
    pub head_sha: Option<String>,
    pub created_at: Option<String>,
}

impl WorkflowRun {
    pub fn is_completed(&self) -> bool {
        self.status.as_deref() == Some("completed")
    }
    pub fn succeeded(&self) -> bool {
        self.conclusion.as_deref() == Some("success")
    }
}

#[derive(Debug, Deserialize)]
struct RunsResponse {
    workflow_runs: Vec<WorkflowRun>,
}

/// A build artifact (`GET …/actions/runs/{id}/artifacts`).
#[derive(Debug, Clone, Deserialize)]
pub struct Artifact {
    pub id: u64,
    pub name: String,
    pub archive_download_url: String,
    #[serde(default)]
    pub expired: bool,
}

#[derive(Debug, Deserialize)]
struct ArtifactsResponse {
    artifacts: Vec<Artifact>,
}

pub struct GithubClient {
    token: String,
    slug: RepoSlug,
    http: reqwest::Client,
    base: String,
}

impl GithubClient {
    pub fn new(token: impl Into<String>, slug: RepoSlug) -> Self {
        Self {
            token: token.into(),
            slug,
            http: reqwest::Client::new(),
            base: GITHUB_API.to_string(),
        }
    }

    /// Point at an alternate API base (tests).
    pub fn with_base_url(mut self, base: impl Into<String>) -> Self {
        self.base = base.into();
        self
    }

    /// `<base>/repos/<owner>/<repo><suffix>` — pure, so URL building is testable.
    pub fn repo_url(&self, suffix: &str) -> String {
        format!(
            "{}/repos/{}/{}{}",
            self.base.trim_end_matches('/'),
            self.slug.owner,
            self.slug.repo,
            suffix
        )
    }

    fn req(&self, method: reqwest::Method, url: String) -> reqwest::RequestBuilder {
        self.http
            .request(method, url)
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header(reqwest::header::USER_AGENT, "vscodium-rust")
    }

    async fn get_json(&self, url: String) -> Result<serde_json::Value> {
        let resp = self.req(reqwest::Method::GET, url).send().await?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(anyhow!("GitHub {status}: {body}"));
        }
        Ok(serde_json::from_str(&body)?)
    }

    /// Fire the workflow on `branch`, passing `git_ref` as the build input.
    pub async fn dispatch_build(
        &self,
        workflow_file: &str,
        branch: &str,
        git_ref: &str,
    ) -> Result<()> {
        let url = self.repo_url(&format!("/actions/workflows/{workflow_file}/dispatches"));
        let body = serde_json::json!({ "ref": branch, "inputs": { "ref": git_ref } });
        let resp = self
            .req(reqwest::Method::POST, url)
            .json(&body)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let detail = resp.text().await.unwrap_or_default();
            return Err(anyhow!("GitHub dispatch {status}: {detail}"));
        }
        Ok(())
    }

    /// The most recent run of `workflow_file`, if any.
    pub async fn latest_run(&self, workflow_file: &str) -> Result<Option<WorkflowRun>> {
        let url = self.repo_url(&format!(
            "/actions/workflows/{workflow_file}/runs?per_page=1"
        ));
        let v = self.get_json(url).await?;
        let resp: RunsResponse = serde_json::from_value(v)?;
        Ok(resp.workflow_runs.into_iter().next())
    }

    /// Fetch one run by id (for polling status/conclusion).
    pub async fn run(&self, run_id: u64) -> Result<WorkflowRun> {
        let url = self.repo_url(&format!("/actions/runs/{run_id}"));
        let v = self.get_json(url).await?;
        Ok(serde_json::from_value(v)?)
    }

    /// Artifacts produced by a run.
    pub async fn run_artifacts(&self, run_id: u64) -> Result<Vec<Artifact>> {
        let url = self.repo_url(&format!("/actions/runs/{run_id}/artifacts"));
        let v = self.get_json(url).await?;
        let resp: ArtifactsResponse = serde_json::from_value(v)?;
        Ok(resp.artifacts)
    }

    /// Download an artifact's zip to `dest`.
    pub async fn download_artifact(&self, artifact: &Artifact, dest: &Path) -> Result<()> {
        if artifact.expired {
            return Err(anyhow!("artifact '{}' has expired", artifact.name));
        }
        let resp = self
            .req(reqwest::Method::GET, artifact.archive_download_url.clone())
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(anyhow!("GitHub artifact download {status}"));
        }
        let bytes = resp.bytes().await?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(dest, &bytes)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> GithubClient {
        GithubClient::new(
            "tok",
            RepoSlug {
                owner: "H4D3ZS".into(),
                repo: "vscodium-rust".into(),
            },
        )
        .with_base_url("https://example.test")
    }

    #[test]
    fn builds_repo_scoped_urls() {
        let c = client();
        assert_eq!(
            c.repo_url("/actions/workflows/ios-build.yml/dispatches"),
            "https://example.test/repos/H4D3ZS/vscodium-rust/actions/workflows/ios-build.yml/dispatches"
        );
        assert_eq!(
            c.repo_url("/actions/runs/42/artifacts"),
            "https://example.test/repos/H4D3ZS/vscodium-rust/actions/runs/42/artifacts"
        );
    }

    #[test]
    fn parses_runs_and_reports_outcome() {
        let json = r#"{"total_count":1,"workflow_runs":[
          {"id":9001,"status":"completed","conclusion":"success",
           "html_url":"https://github.com/x/y/actions/runs/9001","head_sha":"abc","created_at":"2026-10-06T00:00:00Z"}
        ]}"#;
        let resp: RunsResponse = serde_json::from_str(json).unwrap();
        let run = &resp.workflow_runs[0];
        assert_eq!(run.id, 9001);
        assert!(run.is_completed());
        assert!(run.succeeded());
    }

    #[test]
    fn parses_artifacts() {
        let json = r#"{"total_count":1,"artifacts":[
          {"id":555,"name":"ios-ipa","archive_download_url":"https://api.github.com/.../555/zip","expired":false}
        ]}"#;
        let resp: ArtifactsResponse = serde_json::from_str(json).unwrap();
        assert_eq!(resp.artifacts[0].name, "ios-ipa");
        assert!(!resp.artifacts[0].expired);
    }
}
