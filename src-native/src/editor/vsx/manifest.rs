use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub use openvsx::themes::ThemeContribution as ContributedTheme;

pub use openvsx::manifest::SnippetContribution as ContributedSnippet;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ContributedLanguage {
    pub id: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub configuration: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ContributedCommand {
    pub command: String,
    pub title: String,
    pub category: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExtensionContributes {
    #[serde(default)]
    pub themes: Vec<ContributedTheme>,
    #[serde(default)]
    pub snippets: Vec<ContributedSnippet>,
    #[serde(default)]
    pub languages: Vec<ContributedLanguage>,
    #[serde(default)]
    pub commands: Vec<ContributedCommand>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionManifest {
    pub name: String,
    #[serde(rename = "displayName")]
    pub display_name: Option<String>,
    pub version: String,
    #[serde(default = "default_publisher")]
    pub publisher: String,
    pub description: Option<String>,
    pub main: Option<String>,
    pub icon: Option<String>,
    pub contributes: Option<ExtensionContributes>,
    #[serde(skip)]
    pub dir_path: Option<PathBuf>,
    #[serde(skip)]
    pub is_enabled: bool,
}

fn default_publisher() -> String {
    "unknown".to_string()
}

impl ExtensionManifest {
    pub fn id(&self) -> String {
        format!("{}.{}", self.publisher, self.name)
    }

    pub fn display_title(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.name)
    }
}

/// Load and parse extension manifest from a directory containing package.json
pub fn load_manifest_from_dir(dir: &Path) -> Result<ExtensionManifest> {
    let pkg_path = dir.join("package.json");
    let content = fs::read_to_string(&pkg_path)
        .with_context(|| format!("Failed to read package.json from {:?}", pkg_path))?;

    let mut manifest: ExtensionManifest = serde_json::from_str(&content)
        .with_context(|| format!("Failed to parse JSON in {:?}", pkg_path))?;

    manifest.dir_path = Some(dir.to_path_buf());
    manifest.is_enabled = true;
    Ok(manifest)
}

/// Scan an extensions directory and return all discovered extension manifests
pub fn scan_installed_extensions(extensions_dir: &Path) -> Vec<ExtensionManifest> {
    let mut installed = Vec::new();
    if !extensions_dir.exists() {
        return installed;
    }

    if let Ok(entries) = fs::read_dir(extensions_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Ok(manifest) = load_manifest_from_dir(&path) {
                    installed.push(manifest);
                }
            }
        }
    }

    installed
}
