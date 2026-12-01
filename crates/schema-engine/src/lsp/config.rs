//! Server settings (`json.*` / `yaml.*` keys of the client configuration).

use crate::assoc::UserSchema;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Config {
    pub schemas: Vec<UserSchema>,
    pub use_catalog: bool,
    pub validate: bool,
    pub download: bool,
    pub format: bool,
    pub workspace_uri: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self { schemas: Vec::new(), use_catalog: true, validate: true, download: true, format: true, workspace_uri: None }
    }
}

fn flag(section: &Value, path: &[&str]) -> Option<bool> {
    let mut cur = section;
    for p in path {
        cur = cur.get(*p)?;
    }
    cur.as_bool()
}

impl Config {
    /// Read the settings shared by both languages from `section` (`settings.json` or `settings.yaml`).
    pub fn apply_section(&mut self, section: &Value) {
        if let Some(v) = flag(section, &["validate", "enable"]).or_else(|| section.get("validate").and_then(Value::as_bool)) {
            self.validate = v;
        }
        if let Some(v) = flag(section, &["schemaDownload", "enable"]) {
            self.download = v;
        }
        if let Some(v) = flag(section, &["format", "enable"]).or_else(|| section.get("format").and_then(Value::as_bool)) {
            self.format = v;
        }
        if let Some(v) = flag(section, &["schemaStore", "enable"]) {
            self.use_catalog = v;
        }
    }

    /// `yaml.schemas`: `{ "<url>": "<glob>" | ["<glob>", ...] }`.
    pub fn apply_yaml_schemas(&mut self, v: &Value) {
        let Some(map) = v.as_object() else { return };
        self.schemas = map
            .iter()
            .map(|(url, globs)| UserSchema {
                file_match: match globs {
                    Value::String(g) => vec![g.clone()],
                    Value::Array(a) => a.iter().filter_map(|g| g.as_str().map(String::from)).collect(),
                    _ => Vec::new(),
                },
                url: Some(url.clone()),
                schema: None,
            })
            .collect();
    }
}
