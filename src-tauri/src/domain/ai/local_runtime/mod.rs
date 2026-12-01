//! Built-in local AI: detect the hardware (AMD first), pick the Lemonade
//! recipe and a model that fits, install a private Lemonade, pull the models,
//! and serve an OpenAI-compatible endpoint on loopback, with no account.
//!
//! - [`hardware`] / [`gpu_probes`] / [`npu_probes`]: RAM, GPU/VRAM and Ryzen AI NPU detection.
//! - [`recipe`]: which Lemonade recipe/backend fits (ryzenai-llm hybrid, ROCm, Vulkan, CUDA, Metal, CPU).
//! - [`catalog`] + `models.toml`: curated models matched to a memory budget.
//! - [`backend`]: the [`backend::RuntimeBackend`] seam, with three implementations:
//!   [`lemonade`] (primary), [`llamacpp`] (generic fallback), [`unsloth`] (Apple MLX stub).
//! - [`download`], [`archive`], [`process`]: resumable verified downloads, extraction, child processes.
//! - [`manager`]: backend selection, provisioning, start/stop and the default-backend hook.

pub mod archive;
pub mod backend;
pub mod catalog;
pub mod download;
pub mod gpu_probes;
pub mod hardware;
pub mod lemonade;
pub mod llamacpp;
pub mod manager;
pub mod npu_probes;
pub mod paths;
pub mod process;
pub mod recipe;
#[cfg(test)]
mod smoke;
pub mod unsloth;

use serde::{Deserialize, Serialize};

/// User choices, persisted in `<data dir>/vscodium-rust/local-ai.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Catalog id of the chosen chat model; `None` until setup has run.
    pub model: Option<String>,
    /// Backend id (`lemonade`, `llamacpp`); `None` picks automatically.
    #[serde(default)]
    pub backend: Option<String>,
    /// The runtime and models finished downloading, so launch never downloads.
    #[serde(default)]
    pub provisioned: bool,
    /// Start the local AI at launch when no other backend is configured.
    pub enabled: bool,
    /// The user closed the first-run wizard without setting anything up.
    #[serde(default)]
    pub setup_dismissed: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { model: None, backend: None, provisioned: false, enabled: true, setup_dismissed: false }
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

/// Whether to open the first-run wizard: nothing answers on the inference
/// endpoint, and the user has neither set the local AI up nor waved it away.
pub fn needs_first_run(server_unreachable: bool, cfg: &Config) -> bool {
    server_unreachable && cfg.model.is_none() && !cfg.setup_dismissed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_only_when_unreachable_and_never_set_up() {
        let fresh = Config::default();
        assert!(needs_first_run(true, &fresh));
        assert!(!needs_first_run(false, &fresh));
        assert!(!needs_first_run(true, &Config { model: Some("m".into()), ..Config::default() }));
        assert!(!needs_first_run(true, &Config { setup_dismissed: true, ..Config::default() }));
    }

    #[test]
    fn old_config_files_without_newer_fields_still_load() {
        let c: Config = serde_json::from_str(r#"{"model":"m","enabled":true}"#).unwrap();
        assert!(!c.setup_dismissed && !c.provisioned && c.backend.is_none());
    }
}
