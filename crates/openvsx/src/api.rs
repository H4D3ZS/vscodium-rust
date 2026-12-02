//! Open VSX REST API: search and extension metadata.

use crate::http::Http;
use crate::{Error, Result, OPEN_VSX};
use serde::Deserialize;
use std::collections::HashMap;

const API_CAP: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Files {
    pub download: Option<String>,
    pub sha256: Option<String>,
    pub manifest: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchEntry {
    pub namespace: String,
    pub name: String,
    pub version: String,
    pub display_name: Option<String>,
    pub description: Option<String>,
    pub download_count: u64,
    pub average_rating: Option<f64>,
    pub verified: bool,
    pub files: Files,
}

impl SearchEntry {
    pub fn id(&self) -> String {
        format!("{}.{}", self.namespace, self.name)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchResponse {
    pub extensions: Vec<SearchEntry>,
    pub total_size: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PublishedBy {
    pub login_name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExtensionMeta {
    pub namespace: String,
    pub name: String,
    pub version: String,
    pub display_name: Option<String>,
    pub target_platform: String,
    pub verified: bool,
    pub pre_release: bool,
    pub published_by: PublishedBy,
    /// platform -> .vsix URL (all platforms of this version).
    pub downloads: HashMap<String, String>,
    pub download_sizes: HashMap<String, u64>,
    pub files: Files,
}

pub struct Client<H: Http> {
    http: H,
    base: String,
}

impl<H: Http> Client<H> {
    pub fn new(http: H) -> Self {
        Self { http, base: OPEN_VSX.to_string() }
    }

    pub fn with_base(http: H, base: &str) -> Self {
        Self { http, base: base.trim_end_matches('/').to_string() }
    }

    pub fn http(&self) -> &H {
        &self.http
    }

    pub fn search(&self, query: &str, size: u32) -> Result<SearchResponse> {
        let url = format!("{}/api/-/search?query={}&size={size}", self.base, encode(query));
        Ok(serde_json::from_slice(&self.http.get(&url, API_CAP)?)?)
    }

    /// `/api/{ns}/{name}` (latest) or `/api/{ns}/{name}/{version}`.
    pub fn metadata(&self, ext_id: &str, version: Option<&str>) -> Result<ExtensionMeta> {
        let (ns, name) = split_id(ext_id)?;
        let mut url = format!("{}/api/{ns}/{name}", self.base);
        if let Some(v) = version {
            url.push('/');
            url.push_str(&encode(v));
        }
        Ok(serde_json::from_slice(&self.http.get(&url, API_CAP)?)?)
    }

    /// `/api/{ns}/{name}/{platform}/{version}`: the per-platform record that carries
    /// the `.vsix` download and `sha256` file links.
    pub fn platform_metadata(&self, ext_id: &str, platform: &str, version: &str) -> Result<ExtensionMeta> {
        let (ns, name) = split_id(ext_id)?;
        let url = format!("{}/api/{ns}/{name}/{}/{}", self.base, encode(platform), encode(version));
        Ok(serde_json::from_slice(&self.http.get(&url, API_CAP)?)?)
    }
}

pub fn split_id(id: &str) -> Result<(&str, &str)> {
    let ok = |s: &str| !s.is_empty() && !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    match id.split_once('.') {
        Some((a, b)) if ok(a) && ok(b) && !b.contains("..") => Ok((a, b)),
        _ => Err(Error::Invalid(format!("extension id must be publisher.name: {id:?}"))),
    }
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_recorded_search_and_metadata() {
        let s: SearchResponse = serde_json::from_str(include_str!("../tests/fixtures/search.json")).unwrap();
        assert_eq!(s.extensions[0].id(), "rust-lang.rust-analyzer");
        assert!(s.extensions[0].average_rating.is_some_and(|rating| rating > 4.5));
        assert_eq!(s.extensions[1].average_rating, None);
        assert!(s.total_size > 0);
        let m: ExtensionMeta = serde_json::from_str(include_str!("../tests/fixtures/ra_root.json")).unwrap();
        assert!(m.downloads.contains_key("darwin-arm64"));
        assert_eq!(m.download_sizes["darwin-arm64"], 15768738);
    }

    #[test]
    fn rejects_bad_ids() {
        assert!(split_id("rust-lang.rust-analyzer").is_ok());
        assert!(split_id("nodot").is_err());
        assert!(split_id("a/b.c").is_err());
        assert!(split_id("a..b").is_err());
    }
}
