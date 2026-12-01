//! Persistent user decisions, in one JSON file next to the installed extensions.
//!
//! * Capability grants are bound to the source sha256: a new build starts with
//!   no grants.
//! * Workspace extensions are approved per `(workspace path, id)` and bound to
//!   a hash of manifest (which embeds the source hash), so any edit voids the approval (same pattern as
//!   `mcp_registry/workspace.rs`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use extension_protocol::Capability;

#[derive(Default, Serialize, Deserialize)]
struct Data {
    /// id -> (wasm sha256, granted capabilities)
    grants: BTreeMap<String, Grant>,
    /// workspace key -> id -> content hash
    workspaces: BTreeMap<String, BTreeMap<String, String>>,
    disabled: BTreeSet<String>,
    /// id -> source sha256 the user approved to build and run
    #[serde(default)]
    sources: BTreeMap<String, String>,
    /// ids the user allowed to run without an OS sandbox
    #[serde(default)]
    unsandboxed: BTreeSet<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Grant {
    sha256: String,
    capabilities: BTreeSet<Capability>,
}

#[derive(Clone, Debug)]
pub struct Approvals {
    path: PathBuf,
}

fn ws_key(root: &Path) -> String {
    root.canonicalize().unwrap_or_else(|_| root.to_path_buf()).to_string_lossy().into_owned()
}

impl Approvals {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    fn load(&self) -> Data {
        std::fs::read_to_string(&self.path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn save(&self, data: &Data) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(data).map_err(std::io::Error::other)?)?;
        std::fs::rename(tmp, &self.path)
    }

    /// Capabilities the user approved for exactly this build of the extension.
    pub fn granted(&self, id: &str, sha256: &str) -> BTreeSet<Capability> {
        match self.load().grants.get(id) {
            Some(g) if g.sha256 == sha256 => g.capabilities.clone(),
            _ => BTreeSet::new(),
        }
    }

    pub fn grant(&self, id: &str, sha256: &str, caps: &BTreeSet<Capability>) -> std::io::Result<()> {
        let mut data = self.load();
        let g = data.grants.entry(id.to_string()).or_default();
        if g.sha256 != sha256 {
            *g = Grant { sha256: sha256.to_string(), capabilities: BTreeSet::new() };
        }
        g.capabilities.extend(caps.iter().copied());
        self.save(&data)
    }

    pub fn revoke(&self, id: &str) -> std::io::Result<()> {
        let mut data = self.load();
        data.grants.remove(id);
        self.save(&data)
    }

    pub fn workspace_approved(&self, root: &Path, id: &str, hash: &str) -> bool {
        self.load().workspaces.get(&ws_key(root)).and_then(|m| m.get(id)).is_some_and(|h| h == hash)
    }

    pub fn approve_workspace(&self, root: &Path, id: &str, hash: &str) -> std::io::Result<()> {
        let mut data = self.load();
        data.workspaces.entry(ws_key(root)).or_default().insert(id.to_string(), hash.to_string());
        self.save(&data)
    }

    /// The user approved building and running exactly this source tree.
    pub fn source_approved(&self, id: &str, sha256: &str) -> bool {
        self.load().sources.get(id).is_some_and(|s| s == sha256)
    }

    pub fn approve_source(&self, id: &str, sha256: &str) -> std::io::Result<()> {
        let mut data = self.load();
        data.sources.insert(id.to_string(), sha256.to_string());
        self.save(&data)
    }

    pub fn unsandboxed_allowed(&self, id: &str) -> bool {
        self.load().unsandboxed.contains(id)
    }

    pub fn allow_unsandboxed(&self, id: &str) -> std::io::Result<()> {
        let mut data = self.load();
        data.unsandboxed.insert(id.to_string());
        self.save(&data)
    }

    pub fn is_disabled(&self, id: &str) -> bool {
        self.load().disabled.contains(id)
    }

    pub fn set_disabled(&self, id: &str, disabled: bool) -> std::io::Result<()> {
        let mut data = self.load();
        if disabled {
            data.disabled.insert(id.to_string());
        } else {
            data.disabled.remove(id);
        }
        self.save(&data)
    }
}
