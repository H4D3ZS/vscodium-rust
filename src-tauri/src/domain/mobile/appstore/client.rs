//! Minimal async App Store Connect REST client.
//!
//! Wraps `reqwest` with per-request ES256 bearer auth (see [`AscApiKey`]). The
//! endpoint methods here cover the toolchain's read paths today (apps, builds);
//! write paths (upload, TestFlight, submit) build on the same request core.

use anyhow::{anyhow, Result};

use super::models::{App, AscErrorResponse, AscListResponse, Build};
use super::token::AscApiKey;

/// Production App Store Connect API base URL.
pub const ASC_BASE_URL: &str = "https://api.appstoreconnect.apple.com";

pub struct AscClient {
    key: AscApiKey,
    http: reqwest::Client,
    base_url: String,
}

impl AscClient {
    pub fn new(key: AscApiKey) -> Self {
        Self {
            key,
            http: reqwest::Client::new(),
            base_url: ASC_BASE_URL.to_string(),
        }
    }

    /// Point the client at an alternate base URL (used by tests / proxies).
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// Join the base URL and a resource path into a full request URL. Pure and
    /// allocation-cheap so request construction is unit-testable without the
    /// network.
    pub fn endpoint(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.base_url.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    /// Authenticated GET returning parsed JSON, with Apple's error envelope
    /// surfaced on non-2xx responses.
    async fn get_json(&self, path: &str, query: &[(&str, &str)]) -> Result<serde_json::Value> {
        let token = self.key.bearer_token_default()?;
        let resp = self
            .http
            .get(self.endpoint(path))
            .bearer_auth(token)
            .query(query)
            .send()
            .await?;

        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let detail = serde_json::from_str::<AscErrorResponse>(&body)
                .map(|e| e.summary())
                .unwrap_or_else(|_| body.clone());
            return Err(anyhow!("App Store Connect {status}: {detail}"));
        }
        Ok(serde_json::from_str(&body)?)
    }

    /// List apps in the account (`GET /v1/apps`).
    pub async fn list_apps(&self) -> Result<Vec<App>> {
        let v = self.get_json("v1/apps", &[("limit", "200")]).await?;
        let resp: AscListResponse<App> = serde_json::from_value(v)?;
        Ok(resp.data)
    }

    /// List builds for an app, newest first (`GET /v1/builds?filter[app]=…`).
    pub async fn list_builds(&self, app_id: &str) -> Result<Vec<Build>> {
        let v = self
            .get_json(
                "v1/builds",
                &[
                    ("filter[app]", app_id),
                    ("sort", "-uploadedDate"),
                    ("limit", "200"),
                ],
            )
            .await?;
        let resp: AscListResponse<Build> = serde_json::from_value(v)?;
        Ok(resp.data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> AscClient {
        AscClient::new(AscApiKey::new("iss", "kid", "pem"))
            .with_base_url("https://example.test/")
    }

    #[test]
    fn builds_endpoint_urls_without_double_slashes() {
        let c = client();
        assert_eq!(c.endpoint("v1/apps"), "https://example.test/v1/apps");
        assert_eq!(c.endpoint("/v1/builds"), "https://example.test/v1/builds");
    }
}
