//! Everything the IDE needs from the installed extensions: contributes data, language
//! configuration, server detection and the approval-gated launch list.

use crate::langconfig::LanguageConfig;
use crate::manifest::Manifest;
use crate::registry::Registry;
use crate::server::{detect, Detection, LaunchSpec, Which};
use crate::store::{Entry, Store};
use std::path::{Path, PathBuf};

pub struct Loaded {
    pub entry: Entry,
    pub dir: PathBuf,
    pub manifest: Manifest,
    pub detection: Detection,
    /// (language id, parsed language-configuration.json)
    pub language_configs: Vec<(String, LanguageConfig)>,
}

impl Loaded {
    /// Status line for the extensions panel.
    pub fn status(&self) -> String {
        if !self.entry.enabled {
            return "disabled".into();
        }
        match &self.detection {
            Detection::Ready(s) if self.entry.approved.as_deref() == Some(&s.display()) => {
                if s.source == "node" { "server: approved (needs Node)".into() } else { "server: approved".into() }
            }
            Detection::Ready(_) => "server: awaiting your approval".into(),
            other => other.label(),
        }
    }

    pub fn launch_spec(&self) -> Option<&LaunchSpec> {
        match &self.detection {
            Detection::Ready(s) => Some(s),
            _ => None,
        }
    }
}

pub fn load_all(cache: &Path, reg: &Registry, which: Which) -> Vec<Loaded> {
    let store = Store::load(cache);
    store.extensions.values().filter_map(|e| load_one(cache, e, reg, which)).collect()
}

/// Read enabled declarative contributions without probing for server executables.
pub fn enabled_manifests(cache: &Path) -> Vec<(String, PathBuf, Manifest)> {
    let Ok(root) = cache.canonicalize() else {
        return Vec::new();
    };
    Store::load(&root)
        .extensions
        .into_values()
        .filter(|entry| entry.enabled)
        .filter_map(|entry| {
            let dir = Store::ext_dir(&root, &entry).canonicalize().ok()?;
            if dir == root || !dir.starts_with(&root) {
                return None;
            }
            let manifest = Manifest::load(&dir).ok()?;
            Some((entry.id, dir, manifest))
        })
        .collect()
}

fn load_one(cache: &Path, e: &Entry, reg: &Registry, which: Which) -> Option<Loaded> {
    let dir = Store::ext_dir(cache, e);
    let manifest = Manifest::load(&dir).ok()?;
    let detection = detect(&dir, &manifest, reg, which);
    let root = dir.canonicalize().ok()?;
    let language_configs = manifest
        .languages
        .iter()
        .filter_map(|l| {
            let rel = l.configuration.as_deref()?;
            let p = dir.join(rel).canonicalize().ok().filter(|p| p.starts_with(&root))?;
            let cfg = LanguageConfig::parse(&std::fs::read_to_string(p).ok()?).ok()?;
            Some((l.id.clone(), cfg))
        })
        .collect();
    Some(Loaded { entry: e.clone(), dir, manifest, detection, language_configs })
}

/// (language id, launch) for every enabled, user-approved extension server.
/// This is the only list the engine may launch from.
pub fn approved_servers(loaded: &[Loaded]) -> Vec<(String, LaunchSpec)> {
    let mut out = Vec::new();
    for l in loaded.iter().filter(|l| l.entry.enabled) {
        let Some(spec) = l.launch_spec() else { continue };
        if l.entry.approved.as_deref() != Some(&spec.display()) {
            continue;
        }
        for lang in &l.manifest.languages {
            out.push((lang.id.clone(), spec.clone()));
        }
    }
    out
}
