//! Update check and release notes.
//!
//! Ported from upstream's update-status surface. Asks a release feed what the
//! newest version is, compares it with the running build, and hands back the
//! notes — it never downloads or installs anything, because an IDE that
//! replaces its own binary behind your back is not a feature.
//!
//! The feed is a GitHub releases endpoint by default and can be pointed
//! anywhere with `VSCODIUM_RUST_UPDATE_FEED`, so a fork or an internal mirror
//! does not need a code change.

use semver::Version;
use serde::Serialize;
use serde_json::Value;

/// Where to ask, unless overridden.
const DEFAULT_FEED: &str = "https://api.github.com/repos/H4D3ZS/vscodium-rust/releases/latest";

/// The running build, from Cargo at compile time.
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct UpdateStatus {
    pub current: String,
    pub latest: String,
    /// True only when `latest` parses as a strictly newer semver.
    pub update_available: bool,
    pub notes: String,
    pub url: String,
}

pub fn feed_url() -> String {
    std::env::var("VSCODIUM_RUST_UPDATE_FEED").unwrap_or_else(|_| DEFAULT_FEED.to_string())
}

/// Compare two version strings tolerantly.
///
/// Release tags are written `v1.2.3`, `1.2.3`, sometimes with a suffix, so the
/// tag is normalised before parsing. Anything unparseable is treated as "not
/// newer": a malformed tag must never nag the user into chasing a release that
/// may not exist.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let norm = |s: &str| {
        let t = s.trim().trim_start_matches(['v', 'V']);
        Version::parse(t).ok()
    };
    match (norm(latest), norm(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Parse a GitHub-style release payload.
pub fn parse_release(body: &Value, current: &str) -> Option<UpdateStatus> {
    let latest = body
        .get("tag_name")
        .or_else(|| body.get("name"))
        .or_else(|| body.get("version"))
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    if latest.is_empty() {
        return None;
    }
    Some(UpdateStatus {
        update_available: is_newer(&latest, current),
        current: current.to_string(),
        latest,
        notes: body
            .get("body")
            .or_else(|| body.get("notes"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .chars()
            .take(4000)
            .collect(),
        url: body
            .get("html_url")
            .or_else(|| body.get("url"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    })
}

/// Ask the feed. Network failures are reported as errors rather than as "you
/// are up to date", so a silent check cannot be mistaken for a clean result.
pub async fn check() -> Result<UpdateStatus, String> {
    let url = feed_url();
    let resp = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?
        .get(&url)
        // GitHub rejects requests without one.
        .header(reqwest::header::USER_AGENT, "vscodium-rust")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Update check failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Update feed returned HTTP {}", resp.status().as_u16()));
    }
    let body: Value = resp.json().await.map_err(|e| e.to_string())?;
    parse_release(&body, current_version()).ok_or_else(|| "Feed had no version in it".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn version_comparison_is_tolerant_of_tag_styles() {
        assert!(is_newer("v1.1.0", "1.0.0"));
        assert!(is_newer("1.0.1", "v1.0.0"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("0.9.0", "1.0.0"));
        // A prerelease is older than the release, per semver.
        assert!(!is_newer("1.0.0-rc.1", "1.0.0"));
        assert!(is_newer("1.0.0", "1.0.0-rc.1"));
    }

    #[test]
    fn unparseable_versions_never_claim_an_update() {
        // This is the important direction: garbage must not nag.
        assert!(!is_newer("nightly", "1.0.0"));
        assert!(!is_newer("", "1.0.0"));
        assert!(!is_newer("v2", "1.0.0"));
        assert!(!is_newer("1.2.3", "not-a-version"));
    }

    #[test]
    fn parses_a_github_release_payload() {
        let body = json!({
            "tag_name": "v2.0.0",
            "html_url": "https://example.invalid/releases/v2.0.0",
            "body": "  Faster indexer\n  vphone over LAN  "
        });
        let status = parse_release(&body, "1.0.0").unwrap();
        assert!(status.update_available);
        assert_eq!(status.latest, "v2.0.0");
        assert_eq!(status.current, "1.0.0");
        assert!(status.notes.starts_with("Faster indexer"));
        assert!(status.url.contains("releases"));

        // Same version: no update, notes still available.
        let same = parse_release(&json!({ "tag_name": "1.0.0", "body": "x" }), "1.0.0").unwrap();
        assert!(!same.update_available);

        // A payload with no version at all is not a release.
        assert!(parse_release(&json!({ "body": "notes" }), "1.0.0").is_none());
        assert!(parse_release(&json!({ "tag_name": "  " }), "1.0.0").is_none());
    }

    #[test]
    fn notes_are_bounded() {
        let body = json!({ "tag_name": "9.9.9", "body": "x".repeat(10_000) });
        let status = parse_release(&body, "1.0.0").unwrap();
        assert_eq!(status.notes.chars().count(), 4000);
    }

    #[test]
    fn feed_is_overridable() {
        // Default points somewhere, and the override wins.
        assert!(feed_url().starts_with("http"));
        std::env::set_var("VSCODIUM_RUST_UPDATE_FEED", "https://mirror.invalid/latest.json");
        assert_eq!(feed_url(), "https://mirror.invalid/latest.json");
        std::env::remove_var("VSCODIUM_RUST_UPDATE_FEED");
    }
}
