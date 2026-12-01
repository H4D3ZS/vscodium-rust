//! Apple Silicon MLX backend (owner's Unsloth fork): placeholder.
//!
//! One implementation of [`RuntimeBackend`] to fill in. Until then it reports
//! itself unsupported everywhere, so the manager never selects it and macOS
//! uses Lemonade (Metal) or the llama.cpp fallback.

use super::backend::{Job, LocalAi, RuntimeBackend, RuntimeDownload, StageFn};
use super::catalog::ModelEntry;
use super::hardware::HardwareProfile;
use async_trait::async_trait;
use std::sync::atomic::AtomicBool;

pub struct UnslothMlxBackend;

const NOT_YET: &str = "the Unsloth MLX backend is not available yet";

#[async_trait]
impl RuntimeBackend for UnslothMlxBackend {
    fn id(&self) -> &'static str {
        "unsloth-mlx"
    }

    fn label(&self) -> &'static str {
        "Unsloth MLX (Apple Silicon)"
    }

    fn supported(&self, _hw: &HardwareProfile) -> bool {
        false
    }

    fn can_serve(&self, _m: &ModelEntry) -> bool {
        false
    }

    fn installed(&self) -> bool {
        false
    }

    async fn runtime_download(&self, _hw: &HardwareProfile) -> Result<Option<RuntimeDownload>, String> {
        Err(NOT_YET.into())
    }

    async fn install_runtime(&self, _hw: &HardwareProfile, _s: StageFn<'_>, _c: &AtomicBool) -> Result<(), String> {
        Err(NOT_YET.into())
    }

    async fn provision(&self, _job: &Job<'_>, _s: StageFn<'_>, _c: &AtomicBool) -> Result<(), String> {
        Err(NOT_YET.into())
    }

    async fn start(&self, _job: &Job<'_>) -> Result<LocalAi, String> {
        Err(NOT_YET.into())
    }

    fn stop(&self) {}
}
