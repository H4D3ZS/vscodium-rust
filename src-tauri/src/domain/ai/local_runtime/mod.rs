//! Built-in local AI: detect the hardware, pick a model that fits, download a
//! llama.cpp runtime and the model, and serve an OpenAI-compatible endpoint
//! on loopback, with no account and no external install.
//!
//! - [`hardware`] / [`gpu_probes`]: RAM and GPU/VRAM detection behind [`hardware::GpuProbe`].
//! - [`catalog`] + `models.toml`: curated GGUF models matched to a memory budget.
//! - [`download`]: resumable, sha256-verified downloads ([`download::ModelSource`]).
//! - [`release`] / [`install`]: pick, fetch and unpack the official llama.cpp build.
//! - [`server`]: spawn, health-check and stop `llama-server`.
//! - [`manager`]: ties it together and publishes the URL as the default backend.

pub mod catalog;
pub mod download;
pub mod gpu_probes;
pub mod hardware;
pub mod install;
pub mod manager;
pub mod paths;
pub mod release;
pub mod server;
#[cfg(test)]
mod smoke;

use serde::{Deserialize, Serialize};

/// User choices, persisted in `<data dir>/vscodium-rust/local-ai.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Catalog id of the chosen chat model; `None` until setup has run.
    pub model: Option<String>,
    /// Start the local AI at launch when no other backend is configured.
    pub enabled: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { model: None, enabled: true }
    }
}

impl Config {
    pub fn load() -> Self {
        std::fs::read_to_string(paths::config_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(paths::data_root())?;
        std::fs::write(paths::config_path(), serde_json::to_string_pretty(self)?)
    }
}
