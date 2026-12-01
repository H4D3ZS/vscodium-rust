//! The seam between "what to run" and "what runs it".
//!
//! Each runtime is one implementation of [`RuntimeBackend`]: Lemonade
//! (primary), llama.cpp (generic fallback), Unsloth-MLX (Apple Silicon stub).
//! The manager only ever talks to this trait.

use super::catalog::{Catalog, ModelEntry};
use super::download::Progress;
use super::hardware::HardwareProfile;
use super::recipe::RuntimePlan;
use async_trait::async_trait;
use std::sync::atomic::AtomicBool;

/// Progress callback with the artifact being fetched ("Lemonade", a model name).
pub type StageFn<'a> = &'a (dyn Fn(&str, Progress) + Send + Sync);

/// A loopback HTTP endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub port: u16,
}

impl Endpoint {
    pub fn root_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
    /// OpenAI-compatible base URL.
    pub fn base_url(&self) -> String {
        format!("{}/v1", self.root_url())
    }
}

/// What is running, for the UI and for the default-backend hook.
#[derive(Debug, Clone)]
pub struct LocalAi {
    pub backend: &'static str,
    /// The id chat requests must use.
    pub model_id: String,
    pub chat: Endpoint,
    pub embed: Option<Endpoint>,
    pub embed_model: Option<String>,
}

/// Something the runtime itself needs downloaded: shown to the user for
/// consent before anything is fetched.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeDownload {
    pub what: String,
    pub bytes: u64,
    pub source: String,
}

/// Everything a backend needs to know about the job.
pub struct Job<'a> {
    pub hw: &'a HardwareProfile,
    pub catalog: &'a Catalog,
    pub plan: &'a RuntimePlan,
    pub chat: &'a ModelEntry,
}

#[async_trait]
pub trait RuntimeBackend: Send + Sync {
    fn id(&self) -> &'static str;
    fn label(&self) -> &'static str;
    /// Can this backend run on `hw` at all?
    fn supported(&self, hw: &HardwareProfile) -> bool;
    /// Whether the backend can serve this catalog entry by name or file.
    fn can_serve(&self, m: &ModelEntry) -> bool;
    /// Is the runtime itself present?
    fn installed(&self) -> bool;
    /// What installing the runtime would download; `None` when installed.
    async fn runtime_download(&self, hw: &HardwareProfile) -> Result<Option<RuntimeDownload>, String>;
    /// Install the runtime. Only called after the user agreed.
    async fn install_runtime(
        &self,
        hw: &HardwareProfile,
        on_stage: StageFn<'_>,
        cancel: &AtomicBool,
    ) -> Result<(), String>;
    /// Download the chat model (and the embedding model).
    async fn provision(&self, job: &Job<'_>, on_stage: StageFn<'_>, cancel: &AtomicBool) -> Result<(), String>;
    /// Start serving and wait until the chat model answers.
    async fn start(&self, job: &Job<'_>) -> Result<LocalAi, String>;
    fn stop(&self);
}
