//! Known-server registry: `data/known-servers.json`, keyed by extension id.

use crate::Result;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct KnownServer {
    /// Paths inside the extracted extension (executables shipped by the extension).
    pub bundled: Vec<String>,
    /// Executable names resolved on PATH.
    pub path: Vec<String>,
    /// Args for `bundled` / `path` launches.
    pub args: Vec<String>,
    /// Server script inside the extension, run with the user's `node` only.
    pub node_script: Option<String>,
    pub node_args: Vec<String>,
    pub note: Option<String>,
    pub release: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Registry {
    entries: HashMap<String, KnownServer>,
}

const BUILTIN: &str = include_str!("../data/known-servers.json");

impl Registry {
    pub fn builtin() -> Self {
        Self::from_json(BUILTIN).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Self> {
        let raw: HashMap<String, serde_json::Value> = serde_json::from_str(text)?;
        let entries = raw
            .into_iter()
            .filter(|(k, _)| !k.starts_with('_'))
            .filter_map(|(k, v)| Some((k.to_lowercase(), serde_json::from_value(v).ok()?)))
            .collect();
        Ok(Self { entries })
    }

    /// Entries in `over` replace builtin ones (user/community additions).
    pub fn merged(mut self, over: Registry) -> Self {
        self.entries.extend(over.entries);
        self
    }

    pub fn get(&self, ext_id: &str) -> Option<&KnownServer> {
        self.entries.get(&ext_id.to_lowercase())
    }

    pub fn ids(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.entries.keys().map(String::as_str).collect();
        v.sort_unstable();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_covers_required_extensions() {
        let r = Registry::builtin();
        for id in [
            "rust-lang.rust-analyzer",
            "llvm-vs-code-extensions.vscode-clangd",
            "tamasfe.even-better-toml",
            "sumneko.lua",
            "ziglang.vscode-zig",
            "artempyanykh.marksman",
            "golang.go",
            "redhat.vscode-yaml",
            "vscode.json-language-features",
            "vscode.css-language-features",
            "vscode.html-language-features",
        ] {
            assert!(r.get(id).is_some(), "missing {id}");
        }
        assert_eq!(r.get("Rust-Lang.Rust-Analyzer").unwrap().bundled, ["server/rust-analyzer"]);
    }

    #[test]
    fn overrides_win() {
        let o = Registry::from_json(r#"{"sumneko.lua":{"path":["x"]}}"#).unwrap();
        let r = Registry::builtin().merged(o);
        assert_eq!(r.get("sumneko.lua").unwrap().path, ["x"]);
    }
}
