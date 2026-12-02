//! Declarative VSIX color themes. All asset reads stay inside the installed extension.

use crate::assets::{asset_path, load_json};
use crate::{installed::enabled_manifests, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const MAX_INCLUDES: usize = 8;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct ThemeContribution {
    pub id: Option<String>,
    pub label: String,
    #[serde(rename = "uiTheme")]
    pub ui_theme: Option<String>,
    pub path: String,
}

#[derive(Clone, Debug)]
pub struct ThemeSource {
    pub key: String,
    pub label: String,
    pub extension_id: String,
    pub light: bool,
    pub high_contrast: bool,
    root: PathBuf,
    path: PathBuf,
}

impl ThemeSource {
    pub fn new(extension_id: &str, directory: &Path, theme: &ThemeContribution) -> Option<Self> {
        let label = theme.label.trim();
        let path = Path::new(&theme.path);
        if label.is_empty() || theme.path.is_empty() || path.is_absolute() {
            return None;
        }
        let id = theme
            .id
            .as_deref()
            .filter(|id| !id.is_empty())
            .unwrap_or(label);
        let kind = theme.ui_theme.as_deref();
        Some(Self {
            key: format!("vsix/{}/{id}", extension_id.to_ascii_lowercase()),
            label: label.to_owned(),
            extension_id: extension_id.to_owned(),
            light: matches!(kind, Some("vs" | "hc-light")),
            high_contrast: matches!(kind, Some("hc-black" | "hc-light")),
            root: directory.canonicalize().ok()?,
            path: path.to_owned(),
        })
    }

    pub fn load(&self) -> Result<ThemeColors> {
        let root = self.root.canonicalize()?;
        if root != self.root {
            return Err(Error::Unsafe(
                "extension directory moved outside its cache".into(),
            ));
        }
        let file = asset_path(&root, &root, &self.path)?;
        let mut colors = ThemeColors::default();
        load_theme(&root, &file, &mut Vec::new(), &mut colors)?;
        Ok(colors)
    }
}

pub fn installed_themes(cache: &Path) -> Vec<ThemeSource> {
    enabled_manifests(cache)
        .into_iter()
        .flat_map(|(id, dir, manifest)| {
            manifest.themes
                .into_iter()
                .filter_map(move |theme| ThemeSource::new(&id, &dir, &theme))
        })
        .collect()
}

/// Packed RGBA values use the same byte order as CSS hex colors.
#[derive(Debug, Default)]
pub struct ThemeColors {
    pub workbench: BTreeMap<String, u32>,
    pub syntax: BTreeMap<String, u32>,
    pub semantic: BTreeMap<String, u32>,
}

fn load_theme(
    root: &Path,
    file: &Path,
    stack: &mut Vec<PathBuf>,
    out: &mut ThemeColors,
) -> Result<()> {
    if stack.len() >= MAX_INCLUDES || stack.iter().any(|path| path == file) {
        return Err(Error::Invalid("theme include cycle or depth limit".into()));
    }
    stack.push(file.to_owned());
    let base = file.parent().unwrap_or(root);
    let json = load_json(file)?;
    if !json.is_object() {
        return Err(Error::Invalid("theme must contain an object".into()));
    }
    if let Some(include) = json.get("include").and_then(Value::as_str) {
        load_theme(
            root,
            &asset_path(root, base, Path::new(include))?,
            stack,
            out,
        )?;
    }
    if let Some(colors) = json.get("colors").and_then(Value::as_object) {
        for (key, value) in colors {
            if let Some(color) = value.as_str().and_then(parse_color) {
                out.workbench.insert(key.clone(), color);
            }
        }
    }
    if let Some(tokens) = json.get("tokenColors") {
        if let Some(relative) = tokens.as_str() {
            let path = asset_path(root, base, Path::new(relative))?;
            if path.extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("json") || ext.eq_ignore_ascii_case("jsonc")
            }) {
                let external = load_json(&path)?;
                read_token_rules(external.get("tokenColors").unwrap_or(&external), out);
            }
        } else {
            read_token_rules(tokens, out);
        }
    }
    if json.get("semanticHighlighting") == Some(&Value::Bool(false)) {
        out.semantic.clear();
    } else {
        if let Some(tokens) = json.get("semanticTokenColors").and_then(Value::as_object) {
            for (key, value) in tokens {
                if let Some(color) = color_setting(value) {
                    out.semantic.insert(key.clone(), color);
                }
            }
        }
    }
    stack.pop();
    Ok(())
}

fn read_token_rules(value: &Value, out: &mut ThemeColors) {
    let Some(rules) = value.as_array() else {
        return;
    };
    for rule in rules {
        let Some(color) = rule.get("settings").and_then(color_setting) else {
            continue;
        };
        let Some(scopes) = rule.get("scope") else {
            continue;
        };
        let values: Vec<&str> = match scopes {
            Value::String(scope) => vec![scope],
            Value::Array(scopes) => scopes.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        for scope in values.into_iter().flat_map(|scope| scope.split(',')) {
            let scope = scope.trim();
            if !scope.is_empty() {
                out.syntax.insert(scope.to_owned(), color);
            }
        }
    }
}

fn color_setting(value: &Value) -> Option<u32> {
    value
        .as_str()
        .or_else(|| value.get("foreground")?.as_str())
        .and_then(parse_color)
}

fn parse_color(text: &str) -> Option<u32> {
    let hex = text.strip_prefix('#')?;
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        3 | 4 => {
            let mut expanded = 0u32;
            for byte in hex.bytes() {
                let nibble = (byte as char).to_digit(16)?;
                expanded = (expanded << 8) | (nibble * 17);
            }
            Some(if hex.len() == 3 {
                expanded << 8 | 0xff
            } else {
                expanded
            })
        }
        6 => Some(value << 8 | 0xff),
        8 => Some(value),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_assets_cannot_escape_or_form_include_cycles() {
        let cache = tempfile::tempdir().unwrap();
        let extension = cache.path().join("extension");
        std::fs::create_dir(&extension).unwrap();
        std::fs::write(cache.path().join("outside.json"), "{}").unwrap();

        let source = ThemeSource::new(
            "acme.demo",
            &extension,
            &ThemeContribution {
                label: "Demo".into(),
                path: "theme.json".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let theme = extension.join("theme.json");
        std::fs::write(&theme, r#"{"include":"../outside.json"}"#).unwrap();
        assert!(matches!(source.load(), Err(Error::Unsafe(_))));

        std::fs::write(&theme, r#"{"include":"theme.json"}"#).unwrap();
        assert!(matches!(source.load(), Err(Error::Invalid(_))));
    }
}
