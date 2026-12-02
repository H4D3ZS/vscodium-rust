//! VSIX installation and declarative editor contributions.

use anyhow::{anyhow, Context, Result};
use std::collections::HashMap;
use std::fs;
use std::io::{copy, Read, Seek};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

use crate::editor::engine::completion::{CompletionItem, CompletionKind};
use crate::editor::engine::vsx::languages::LanguageServiceRegistry;
use openvsx::manifest::SnippetContribution;
use openvsx::themes::{ThemeContribution, ThemeSource};
use super::manifest::{
    load_manifest_from_dir, scan_installed_extensions, ExtensionManifest,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtensionStatus {
    NotInstalled,
    Installing,
    Installed,
    Uninstalling,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct MarketplaceEntry {
    pub namespace: String,
    pub name: String,
    pub version: String,
    pub display_name: String,
    pub description: String,
    pub download_count: u64,
    pub average_rating: f64,
    pub status: ExtensionStatus,
}

#[derive(Clone, Debug)]
pub struct VsxManager {
    pub extensions_dir: PathBuf,
    pub installed: Vec<ExtensionManifest>,
    pub themes: Vec<openvsx::themes::ThemeSource>,
    pub marketplace_results: Vec<MarketplaceEntry>,
    pub search_query: String,
    pub is_searching: bool,
    pub error_message: Option<String>,
    pub language_services: LanguageServiceRegistry,
}

impl VsxManager {
    pub fn new(extensions_dir: PathBuf) -> Self {
        if !extensions_dir.exists() {
            let _ = fs::create_dir_all(&extensions_dir);
        }

        let mut installed = scan_installed_extensions(&extensions_dir);
        installed.sort_by(|a, b| a.dir_path.cmp(&b.dir_path));

        let mut manager = Self {
            extensions_dir,
            installed,
            themes: Vec::new(),
            marketplace_results: Vec::new(),
            search_query: String::new(),
            is_searching: false,
            error_message: None,
            language_services: LanguageServiceRegistry::new(),
        };
        manager.refresh_contributions();
        manager
    }

    pub fn refresh_contributions(&mut self) {
        self.load_contributions(&crate::editor::engine::lsp::ext_servers::cache_dir());
    }

    fn load_contributions(&mut self, cache: &Path) {
        let mut themes = Vec::new();
        let mut snippets = HashMap::new();
        for (id, dir, manifest) in openvsx::installed::enabled_manifests(cache) {
            themes.extend(theme_sources(&id, &dir, &manifest.themes));
            load_snippets(&mut snippets, &dir, &manifest.snippets);
        }
        if let Ok(root) = self.extensions_dir.canonicalize() {
            for manifest in self.installed.iter().filter(|manifest| manifest.is_enabled) {
                let Some(dir) = manifest
                    .dir_path
                    .as_ref()
                    .and_then(|dir| dir.canonicalize().ok())
                    .filter(|dir| *dir != root && dir.starts_with(&root))
                else {
                    continue;
                };
                if let Some(contributes) = &manifest.contributes {
                    themes.extend(theme_sources(&manifest.id(), &dir, &contributes.themes));
                    load_snippets(&mut snippets, &dir, &contributes.snippets);
                }
            }
        }
        themes.sort_by(|a, b| a.key.cmp(&b.key));
        themes.dedup_by(|a, b| a.key == b.key);
        themes.sort_by(|a, b| a.label.cmp(&b.label));
        self.themes = themes;
        self.language_services.replace_snippets(snippets);
    }

    pub fn apply_search_results(&mut self, query: &str, mut results: Vec<MarketplaceEntry>) {
        self.search_query = query.to_string();
        self.is_searching = false;
        self.error_message = None;

        for entry in &mut results {
            let is_installed = self
                .installed
                .iter()
                .any(|m| m.name == entry.name && m.publisher == entry.namespace);
            entry.status = if is_installed {
                ExtensionStatus::Installed
            } else {
                ExtensionStatus::NotInstalled
            };
        }

        self.marketplace_results = results;
    }

    /// Search Open VSX marketplace (blocking - call from background thread or on-demand)
    pub fn search_marketplace(&mut self, query: &str) -> Result<()> {
        self.search_query = query.to_string();
        self.is_searching = true;
        self.error_message = None;

        let res = fetch_marketplace_raw(query);
        match res {
            Ok(results) => {
                self.apply_search_results(query, results);
                Ok(())
            }
            Err(e) => {
                self.is_searching = false;
                let msg = e.to_string();
                self.error_message = Some(msg.clone());
                Err(anyhow!(msg))
            }
        }
    }

    pub fn finish_extension_install(
        &mut self,
        target_dir: &Path,
        publisher: &str,
        name: &str,
    ) -> Result<String> {
        let manifest = load_manifest_from_dir(target_dir)?;
        self.installed.retain(|installed| installed.dir_path != manifest.dir_path);
        self.installed.push(manifest);
        self.refresh_contributions();

        // Update marketplace status
        for entry in &mut self.marketplace_results {
            if entry.namespace == publisher && entry.name == name {
                entry.status = ExtensionStatus::Installed;
            }
        }

        Ok(format!("{}.{}", publisher, name))
    }

    /// Install an extension from Open VSX (blocking)
    pub fn install_extension(
        &mut self,
        publisher: &str,
        name: &str,
        version: &str,
    ) -> Result<String> {
        let target_dir = download_and_extract_vsix(publisher, name, version, &self.extensions_dir)?;
        self.finish_extension_install(&target_dir, publisher, name)
    }

    /// Uninstall an extension by ID (publisher.name)
    pub fn uninstall_extension(&mut self, extension_id: &str) -> Result<()> {
        let idx = self.installed.iter().position(|m| m.id() == extension_id);

        if let Some(idx) = idx {
            let manifest = &self.installed[idx];
            if let Some(dir) = &manifest.dir_path {
                if dir.exists() {
                    fs::remove_dir_all(dir).with_context(|| {
                        format!("Failed to remove extension directory {:?}", dir)
                    })?;
                }
            }
            self.installed.remove(idx);
            self.refresh_contributions();

            // Update marketplace status
            for entry in &mut self.marketplace_results {
                let eid = format!("{}.{}", entry.namespace, entry.name);
                if eid == extension_id {
                    entry.status = ExtensionStatus::NotInstalled;
                }
            }

            Ok(())
        } else {
            Err(anyhow!(
                "Extension {} not found in installed list",
                extension_id
            ))
        }
    }

    pub fn installed_count(&self) -> usize {
        self.installed.len()
    }

    pub fn is_extension_installed(&self, publisher: &str, name: &str) -> bool {
        let id = format!("{publisher}.{name}");
        self.installed.iter().any(|m| m.id() == id)
    }
}

fn extract_vsix_entries(
    archive: &mut ZipArchive<impl Read + Seek>,
    target_dir: &Path,
) -> Result<()> {
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let outpath = match file.enclosed_name() {
            Some(path) => {
                let path_str = path.to_string_lossy();
                if path_str.starts_with("extension/") {
                    target_dir.join(&path_str[10..])
                } else {
                    continue;
                }
            }
            None => continue,
        };

        if file.is_dir() {
            fs::create_dir_all(&outpath)?;
        } else {
            if let Some(p) = outpath.parent() {
                if !p.exists() {
                    fs::create_dir_all(p)?;
                }
            }
            let mut outfile = fs::File::create(&outpath)?;
            copy(&mut file, &mut outfile)?;
        }
    }
    Ok(())
}

/// Standalone function to fetch marketplace entries from Open VSX (run on background executor)
fn theme_sources<'a>(
    id: &'a str,
    directory: &'a Path,
    themes: &'a [ThemeContribution],
) -> impl Iterator<Item = ThemeSource> + 'a {
    themes.iter().filter_map(move |theme| ThemeSource::new(id, directory, theme))
}

fn load_snippets(
    index: &mut HashMap<String, Vec<CompletionItem>>,
    directory: &Path,
    contributions: &[SnippetContribution],
) {
    for contribution in contributions {
        let Ok(snippets) = openvsx::snippets::load(directory, contribution) else {
            continue;
        };
        for snippet in snippets {
            let items: Vec<_> = snippet.prefixes.into_iter().map(|label| CompletionItem {
                label,
                kind: CompletionKind::Snippet,
                detail: snippet.description.clone(),
                insert_text: snippet.body.clone(),
                replace_start: None,
                docs: String::new(),
                source: "Snippets".into(),
            }).collect();
            if snippet.languages.is_empty() {
                index.entry(String::new()).or_default().extend(items);
            } else {
                for language in snippet.languages {
                    index.entry(language).or_default().extend(items.iter().cloned());
                }
            }
        }
    }
}

pub fn fetch_marketplace_raw(query: &str) -> Result<Vec<MarketplaceEntry>> {
    let url = if query.is_empty() {
        "https://open-vsx.org/api/-/search?size=20&sortBy=downloadCount".to_string()
    } else {
        format!(
            "https://open-vsx.org/api/-/search?query={}&size=20",
            urlencoding::encode(query)
        )
    };

    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| anyhow!("Failed to create HTTP client: {e}"))?;

    let response = client.get(&url).send().map_err(|e| {
        if e.is_timeout() {
            anyhow!("Open VSX timed out — check your connection and retry")
        } else if e.is_connect() {
            anyhow!("Cannot reach open-vsx.org — check your network")
        } else {
            anyhow!("Open VSX request failed: {e}")
        }
    })?;

    if !response.status().is_success() {
        let status = response.status();
        return Err(anyhow!("Open VSX returned {status}"));
    }

    let data: serde_json::Value = response
        .json()
        .map_err(|e| anyhow!("Open VSX sent malformed JSON: {e}"))?;

    let mut results = Vec::new();
    if let Some(extensions) = data.get("extensions").and_then(|e| e.as_array()) {
        for ext in extensions {
            let namespace = ext
                .get("namespace")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let name = ext
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let version = ext
                .get("version")
                .and_then(|v| v.as_str())
                .unwrap_or("0.0.0")
                .to_string();
            let display_name = ext
                .get("displayName")
                .and_then(|v| v.as_str())
                .unwrap_or(&name)
                .to_string();
            let description = ext
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let download_count = ext
                .get("downloadCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let average_rating = ext
                .get("averageRating")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);

            results.push(MarketplaceEntry {
                namespace,
                name,
                version,
                display_name,
                description,
                download_count,
                average_rating,
                status: ExtensionStatus::NotInstalled,
            });
        }
    }

    Ok(results)
}

/// Standalone function to download and extract a VSIX package (run on background executor)
pub fn download_and_extract_vsix(
    publisher: &str,
    name: &str,
    version: &str,
    extensions_dir: &Path,
) -> Result<PathBuf> {
    let download_url = format!(
        "https://open-vsx.org/api/{}/{}/{}/file/{}.{}-{}.vsix",
        publisher, name, version, publisher, name, version
    );

    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()?;

    let response = client.get(&download_url).send()?;
    if !response.status().is_success() {
        return Err(anyhow!(
            "Failed to download extension: {}",
            response.status()
        ));
    }

    let bytes = response.bytes()?;
    let reader = std::io::Cursor::new(bytes);
    let mut archive = ZipArchive::new(reader)?;

    let target_dir = extensions_dir.join(format!("{}.{}-{}", publisher, name, version));
    if !target_dir.exists() {
        fs::create_dir_all(&target_dir)?;
    }

    extract_vsix_entries(&mut archive, &target_dir)?;
    Ok(target_dir)
}

// Inline URL encoding to avoid adding another dependency
pub mod urlencoding {
    pub fn encode(input: &str) -> String {
        let mut result = String::with_capacity(input.len() * 3);
        for byte in input.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    result.push(byte as char);
                }
                _ => {
                    result.push('%');
                    result.push_str(&format!("{:02X}", byte));
                }
            }
        }
        result
    }
}

