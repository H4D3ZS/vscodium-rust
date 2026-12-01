//! Which schema applies to a file: `$schema`, `json.schemas` settings, schemastore catalog.

use crate::ast::Node;
use crate::glob;
use serde_json::Value;

/// Schemastore catalog snapshot (Apache-2.0), trimmed to name, url and fileMatch.
const BUNDLED: &str = include_str!("../data/schemastore-catalog.json");

#[derive(Debug, Clone)]
pub struct CatalogEntry {
    pub name: String,
    pub url: String,
    pub file_match: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub entries: Vec<CatalogEntry>,
}

impl Catalog {
    /// The snapshot compiled into the binary.
    pub fn bundled() -> Self {
        Self::from_json(BUNDLED).unwrap_or_default()
    }

    /// Accepts the trimmed snapshot format and the full schemastore `catalog.json`.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let list = v.get("s").or_else(|| v.get("schemas")).and_then(Value::as_array).ok_or("no schema list")?;
        let strs = |x: Option<&Value>| -> Vec<String> {
            x.and_then(Value::as_array).map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default()
        };
        let entries = list
            .iter()
            .filter_map(|e| {
                let name = e.get("n").or_else(|| e.get("name"))?.as_str()?.to_string();
                let url = e.get("u").or_else(|| e.get("url"))?.as_str()?.to_string();
                Some(CatalogEntry { name, url, file_match: strs(e.get("f").or_else(|| e.get("fileMatch"))) })
            })
            .collect();
        Ok(Self { entries })
    }

    /// Best entry for `path`: the matching pattern with the most literal characters wins.
    pub fn find(&self, path: &str) -> Option<&CatalogEntry> {
        self.entries
            .iter()
            .filter_map(|e| best_score(&e.file_match, path).map(|s| (s, e)))
            .max_by_key(|(s, _)| *s)
            .map(|(_, e)| e)
    }
}

fn best_score(patterns: &[String], path: &str) -> Option<usize> {
    let mut hit = None;
    for p in patterns {
        if let Some(neg) = p.strip_prefix('!') {
            if glob::matches(neg, path) {
                return None;
            }
        } else if glob::matches(p, path) {
            hit = hit.max(Some(p.chars().filter(|c| !matches!(c, '*' | '?')).count()));
        }
    }
    hit
}

/// One `json.schemas` / `yaml.schemas` style entry.
#[derive(Debug, Clone, Default)]
pub struct UserSchema {
    pub file_match: Vec<String>,
    pub url: Option<String>,
    pub schema: Option<Value>,
}

impl UserSchema {
    /// Parse the VS Code `json.schemas` array.
    pub fn list_from_json(v: &Value) -> Vec<UserSchema> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .map(|e| UserSchema {
                        file_match: e.get("fileMatch").and_then(Value::as_array).map(|m| m.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default(),
                        url: e.get("url").and_then(Value::as_str).map(String::from),
                        schema: e.get("schema").cloned(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone)]
pub enum SchemaSource {
    /// `$schema` property or YAML modeline.
    Declared,
    Settings,
    Catalog(String),
}

#[derive(Debug, Clone)]
pub struct SchemaRef {
    pub uri: String,
    pub inline: Option<Value>,
    pub source: SchemaSource,
}

#[derive(Debug, Clone, Default)]
pub struct Associations {
    pub user: Vec<UserSchema>,
    pub catalog: Catalog,
    pub use_catalog: bool,
    /// Directory (file URI) that relative `url` settings resolve against.
    pub workspace_uri: Option<String>,
}

impl Associations {
    pub fn new(catalog: Catalog) -> Self {
        Self { user: Vec::new(), catalog, use_catalog: true, workspace_uri: None }
    }

    /// Declared `$schema` first, then user settings, then the catalog.
    pub fn resolve(&self, doc_path: &str, root: Option<&Node>, declared: Option<&str>) -> Option<SchemaRef> {
        let declared = declared.map(String::from).or_else(|| root.and_then(|r| r.get("$schema")).and_then(|n| n.as_str().map(String::from)));
        if let Some(d) = declared.filter(|d| !d.is_empty()) {
            return Some(SchemaRef { uri: self.absolute(&d), inline: None, source: SchemaSource::Declared });
        }
        for (i, u) in self.user.iter().enumerate() {
            if best_score(&u.file_match, doc_path).is_some() {
                let uri = match &u.url {
                    Some(url) => self.absolute(url),
                    None => format!("inline://settings/{i}"),
                };
                return Some(SchemaRef { uri, inline: u.schema.clone(), source: SchemaSource::Settings });
            }
        }
        if self.use_catalog {
            let e = self.catalog.find(doc_path)?;
            return Some(SchemaRef { uri: e.url.clone(), inline: None, source: SchemaSource::Catalog(e.name.clone()) });
        }
        None
    }

    /// Resolve relative file references against the workspace folder.
    pub fn absolute(&self, url: &str) -> String {
        if url.contains("://") || url.starts_with("urn:") {
            return url.to_string();
        }
        let base = self.workspace_uri.as_deref().unwrap_or("file:///");
        let base = if base.ends_with('/') { base.to_string() } else { format!("{base}/") };
        crate::registry::join(&base, url)
    }
}
