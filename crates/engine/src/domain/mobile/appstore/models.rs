//! App Store Connect resource models (a subset).
//!
//! The API is JSON:API shaped: every response wraps resources in a `data`
//! envelope where each resource has an `id`, a `type`, and an `attributes`
//! object. We model only the fields the toolchain uses and ignore the rest.

use serde::Deserialize;

/// A JSON:API list response (`GET` collection endpoints).
#[derive(Debug, Clone, Deserialize)]
pub struct AscListResponse<T> {
    pub data: Vec<T>,
    #[serde(default)]
    pub links: Option<PagingLinks>,
}

/// A JSON:API single-resource response (`GET`/`POST` one resource).
#[derive(Debug, Clone, Deserialize)]
pub struct AscSingleResponse<T> {
    pub data: T,
}

/// Pagination links; `next` is present while more pages remain.
#[derive(Debug, Clone, Deserialize)]
pub struct PagingLinks {
    #[serde(rename = "self")]
    pub self_link: Option<String>,
    pub next: Option<String>,
}

/// An app record (`/v1/apps`).
#[derive(Debug, Clone, Deserialize)]
pub struct App {
    pub id: String,
    #[serde(default)]
    pub attributes: AppAttributes,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AppAttributes {
    pub name: Option<String>,
    #[serde(rename = "bundleId")]
    pub bundle_id: Option<String>,
    pub sku: Option<String>,
    #[serde(rename = "primaryLocale")]
    pub primary_locale: Option<String>,
}

/// A build record (`/v1/builds`) — the unit TestFlight and App Store submission
/// operate on.
#[derive(Debug, Clone, Deserialize)]
pub struct Build {
    pub id: String,
    #[serde(default)]
    pub attributes: BuildAttributes,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct BuildAttributes {
    pub version: Option<String>,
    #[serde(rename = "uploadedDate")]
    pub uploaded_date: Option<String>,
    #[serde(rename = "expirationDate")]
    pub expiration_date: Option<String>,
    #[serde(rename = "processingState")]
    pub processing_state: Option<String>,
    #[serde(rename = "expired")]
    pub expired: Option<bool>,
}

/// An App Store Connect error payload (non-2xx responses carry `errors`).
#[derive(Debug, Clone, Deserialize)]
pub struct AscErrorResponse {
    pub errors: Vec<AscError>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AscError {
    pub status: Option<String>,
    pub code: Option<String>,
    pub title: Option<String>,
    pub detail: Option<String>,
}

impl AscErrorResponse {
    /// A compact single-line summary for logs/toasts.
    pub fn summary(&self) -> String {
        self.errors
            .iter()
            .map(|e| {
                let title = e.title.as_deref().unwrap_or("error");
                match &e.detail {
                    Some(d) => format!("{title}: {d}"),
                    None => title.to_string(),
                }
            })
            .collect::<Vec<_>>()
            .join("; ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_apps_list_response() {
        let json = r#"{
          "data": [
            {
              "type": "apps",
              "id": "6450000001",
              "attributes": {
                "name": "Cyber Ifrit",
                "bundleId": "run.cyberifrit.app",
                "sku": "CYBERIFRIT01",
                "primaryLocale": "en-US"
              }
            }
          ],
          "links": { "self": "https://api.appstoreconnect.apple.com/v1/apps" }
        }"#;

        let resp: AscListResponse<App> = serde_json::from_str(json).expect("parses");
        assert_eq!(resp.data.len(), 1);
        let app = &resp.data[0];
        assert_eq!(app.id, "6450000001");
        assert_eq!(app.attributes.name.as_deref(), Some("Cyber Ifrit"));
        assert_eq!(app.attributes.bundle_id.as_deref(), Some("run.cyberifrit.app"));
        assert!(resp.links.unwrap().next.is_none());
    }

    #[test]
    fn parses_build_and_ignores_unknown_fields() {
        let json = r#"{
          "data": {
            "type": "builds",
            "id": "B123",
            "attributes": {
              "version": "42",
              "processingState": "VALID",
              "uploadedDate": "2026-10-06T00:00:00Z",
              "someFutureField": "ignored"
            }
          }
        }"#;
        let resp: AscSingleResponse<Build> = serde_json::from_str(json).expect("parses");
        assert_eq!(resp.data.id, "B123");
        assert_eq!(resp.data.attributes.version.as_deref(), Some("42"));
        assert_eq!(resp.data.attributes.processing_state.as_deref(), Some("VALID"));
    }

    #[test]
    fn summarizes_error_response() {
        let json = r#"{
          "errors": [
            { "status": "409", "code": "ENTITY_ERROR", "title": "Conflict",
              "detail": "The bundle version must be higher than the previously uploaded version." }
          ]
        }"#;
        let err: AscErrorResponse = serde_json::from_str(json).expect("parses");
        assert!(err.summary().contains("Conflict"));
        assert!(err.summary().contains("higher than"));
    }
}
