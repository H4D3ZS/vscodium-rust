//! The nuclei template data model (serde). The field shapes are identical in
//! YAML (the real templates, loaded in a later phase) and JSON (the offline
//! test fixtures), so the same structs deserialize from both. Only the HTTP
//! protocol is modeled; unsupported matcher/extractor `type`s deserialize into
//! the flat structs below and evaluate to no-ops.

use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;

/// A nuclei template (HTTP protocol subset).
#[derive(Debug, Clone, Deserialize)]
pub struct Template {
    pub id: String,
    #[serde(default)]
    pub info: Info,
    /// `http:` (modern) or `requests:` (legacy) request blocks.
    #[serde(default, alias = "requests")]
    pub http: Vec<HttpRequest>,
}

/// Template metadata shown in the catalog and findings.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Info {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub description: String,
    /// nuclei `tags` may be a comma-string or a YAML sequence; folded to a
    /// single comma-joined string.
    #[serde(default, deserialize_with = "de_tags")]
    pub tags: String,
}

/// One HTTP request block with its matchers and extractors.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct HttpRequest {
    #[serde(default = "default_method")]
    pub method: String,
    #[serde(default)]
    pub path: Vec<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default, rename = "matchers-condition")]
    pub matchers_condition: Condition,
    #[serde(default)]
    pub matchers: Vec<Matcher>,
    #[serde(default)]
    pub extractors: Vec<Extractor>,
}

fn default_method() -> String {
    "GET".into()
}

fn default_part() -> String {
    "body".into()
}

/// And/or combinator for matcher lists and multi-pattern matchers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Condition {
    And,
    #[default]
    Or,
}

/// A single matcher. Flat (rather than per-type structs) so an unknown `type`
/// deserializes harmlessly and simply evaluates to a non-match.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Matcher {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default = "default_part")]
    pub part: String,
    #[serde(default)]
    pub condition: Condition,
    #[serde(default)]
    pub negative: bool,
    #[serde(default)]
    pub words: Vec<String>,
    #[serde(default)]
    pub regex: Vec<String>,
    #[serde(default)]
    pub status: Vec<u16>,
    #[serde(default)]
    pub size: Vec<usize>,
    /// `word` matchers may be case-insensitive.
    #[serde(default)]
    pub case_insensitive: bool,
}

/// A single extractor (regex capture or key-value header lookup).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Extractor {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_part")]
    pub part: String,
    #[serde(default)]
    pub regex: Vec<String>,
    /// Capture group for `regex` extractors (0 = the whole match).
    #[serde(default)]
    pub group: usize,
    /// Header keys for `kval` extractors.
    #[serde(default)]
    pub kval: Vec<String>,
}

/// Deserialize nuclei `tags`, which may be a comma-string or a YAML sequence,
/// into a single comma-joined string (missing/null becomes empty).
fn de_tags<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum TagsRepr {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Option::<TagsRepr>::deserialize(deserializer)? {
        Some(TagsRepr::One(s)) => s,
        Some(TagsRepr::Many(v)) => v.join(","),
        None => String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_a_realistic_template_from_json() {
        // Same field shapes as the YAML templates; JSON keeps the test offline.
        let src = r#"{
          "id": "example-admin",
          "info": { "name": "Admin Panel", "severity": "high", "tags": "panel,exposure" },
          "http": [{
            "method": "GET",
            "path": ["{{BaseURL}}/admin", "{{BaseURL}}/login"],
            "matchers-condition": "and",
            "matchers": [
              { "type": "status", "status": [200] },
              { "type": "word", "part": "body", "words": ["admin panel"], "condition": "or" }
            ],
            "extractors": [ { "type": "regex", "part": "body", "regex": ["version ([0-9.]+)"], "group": 1 } ]
          }]
        }"#;
        let t: Template = serde_json::from_str(src).unwrap();
        assert_eq!(t.id, "example-admin");
        assert_eq!(t.info.severity, "high");
        assert_eq!(t.http.len(), 1);
        let r = &t.http[0];
        assert_eq!(r.method, "GET");
        assert_eq!(r.path.len(), 2);
        assert_eq!(r.matchers_condition, Condition::And);
        assert_eq!(r.matchers.len(), 2);
        assert_eq!(r.matchers[0].kind, "status");
        assert_eq!(r.extractors[0].group, 1);
    }

    #[test]
    fn legacy_requests_alias_and_defaults_apply() {
        let t: Template =
            serde_json::from_str(r#"{"id":"x","requests":[{"path":["{{BaseURL}}/"]}]}"#).unwrap();
        assert_eq!(t.http.len(), 1);
        assert_eq!(t.http[0].method, "GET"); // default_method
        assert_eq!(t.http[0].matchers_condition, Condition::Or); // Condition default
    }

    #[test]
    fn unknown_matcher_type_still_deserializes() {
        let t: Template = serde_json::from_str(
            r#"{"id":"x","http":[{"matchers":[{"type":"dsl","dsl":["len(body)>0"]}]}]}"#,
        )
        .unwrap();
        assert_eq!(t.http[0].matchers[0].kind, "dsl");
    }
}
