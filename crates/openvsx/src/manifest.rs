//! `extension/package.json` parser: identity plus the declarative `contributes` data.

use crate::themes::ThemeContribution;
use crate::{Error, Result};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::path::Path;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct LanguageContribution {
    pub id: String,
    pub extensions: Vec<String>,
    pub filenames: Vec<String>,
    pub aliases: Vec<String>,
    /// Relative path to language-configuration.json.
    pub configuration: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct GrammarContribution {
    pub language: Option<String>,
    #[serde(rename = "scopeName")]
    pub scope_name: String,
    pub path: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, serde::Serialize)]
#[serde(default)]
pub struct SnippetContribution {
    pub language: String,
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub display_name: Option<String>,
    pub main: Option<String>,
    pub languages: Vec<LanguageContribution>,
    pub grammars: Vec<GrammarContribution>,
    pub snippets: Vec<SnippetContribution>,
    pub themes: Vec<ThemeContribution>,
    /// `configurationDefaults` merged with each `configuration` property's `default`.
    pub config_defaults: Map<String, Value>,
    /// Raw package.json for server-detection hints.
    pub raw: Value,
}

impl Manifest {
    pub fn id(&self) -> String {
        format!("{}.{}", self.publisher, self.name).to_lowercase()
    }

    pub fn load(ext_dir: &Path) -> Result<Self> {
        let root = ext_dir.canonicalize()?;
        let file = root.join("package.json").canonicalize()?;
        if !file.starts_with(&root) || !file.is_file() {
            return Err(Error::Unsafe("extension manifest is outside its directory".into()));
        }
        let text = core_kit::read_text_capped(&file, 512 * 1024)?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self> {
        let raw: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
        let s = |k: &str| raw.get(k).and_then(Value::as_str).map(str::to_string);
        let (Some(name), Some(publisher)) = (s("name"), s("publisher")) else {
            return Err(Error::Invalid("package.json needs name and publisher".into()));
        };
        let c = raw.get("contributes").cloned().unwrap_or(Value::Null);
        Ok(Self {
            name,
            publisher,
            version: s("version").unwrap_or_default(),
            display_name: s("displayName").filter(|d| !d.starts_with('%')),
            main: s("main"),
            languages: list(&c, "languages"),
            grammars: list(&c, "grammars"),
            snippets: list(&c, "snippets"),
            themes: list(&c, "themes"),
            config_defaults: defaults(&c),
            raw,
        })
    }
}

/// Deserialize one `contributes.<key>` array, skipping malformed entries.
fn list<T: serde::de::DeserializeOwned>(c: &Value, key: &str) -> Vec<T> {
    c.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
        .unwrap_or_default()
}

fn defaults(c: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    let configs: Vec<&Value> = match c.get("configuration") {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(v @ Value::Object(_)) => vec![v],
        _ => vec![],
    };
    for cfg in configs {
        if let Some(props) = cfg.get("properties").and_then(Value::as_object) {
            for (k, v) in props {
                if let Some(d) = v.get("default") {
                    out.insert(k.clone(), d.clone());
                }
            }
        }
    }
    if let Some(d) = c.get("configurationDefaults").and_then(Value::as_object) {
        for (k, v) in d {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PKG: &str = r#"{
      "name": "demo", "publisher": "Acme", "version": "1.2.3", "displayName": "Demo",
      "contributes": {
        "languages": [{"id":"demo","extensions":[".dm"],"aliases":["Demo"],"configuration":"./lc.json"}, 5],
        "grammars": [{"language":"demo","scopeName":"source.demo","path":"./g.json"}],
        "snippets": [{"language":"demo","path":"./s.json"}],
        "configuration": {"properties": {"demo.tab": {"default": 4}, "demo.none": {}}},
        "configurationDefaults": {"[demo]": {"editor.tabSize": 2}}
      }}"#;

    #[test]
    fn parses_contributes() {
        let m = Manifest::parse(PKG).unwrap();
        assert_eq!(m.id(), "acme.demo");
        assert_eq!(m.languages.len(), 1);
        assert_eq!(m.languages[0].configuration.as_deref(), Some("./lc.json"));
        assert_eq!(m.grammars[0].scope_name, "source.demo");
        assert_eq!(m.snippets[0].path, "./s.json");
        assert_eq!(m.config_defaults["demo.tab"], 4);
        assert!(m.config_defaults.contains_key("[demo]"));
        assert!(!m.config_defaults.contains_key("demo.none"));
    }

    #[test]
    fn requires_identity() {
        assert!(Manifest::parse("{}").is_err());
    }
}
