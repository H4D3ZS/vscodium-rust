//! Generic fallback backend: the official llama.cpp `llama-server` release
//! build, one server per model, with this crate's own downloader.

pub mod install;
pub mod release;
pub mod server;

use super::backend::{Endpoint, Job, LocalAi, RuntimeBackend, RuntimeDownload, StageFn};
use super::catalog::{Catalog, ModelEntry};
use super::download::{download, ModelSource, Progress};
use super::hardware::HardwareProfile;
use super::{paths, process};
use async_trait::async_trait;
use server::ServerSpec;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

const EMBED_CTX: u64 = 2048;

pub struct LlamaCppBackend;

fn model_path(m: &ModelEntry) -> Option<PathBuf> {
    m.gguf().map(|g| paths::models_dir().join(g.file_name()))
}

fn embedding_for<'a>(job: &Job<'a>) -> Option<&'a ModelEntry> {
    job.catalog.embedding(job.plan, &|m| m.gguf().is_some())
}

#[async_trait]
impl RuntimeBackend for LlamaCppBackend {
    fn id(&self) -> &'static str {
        "llamacpp"
    }

    fn label(&self) -> &'static str {
        "llama.cpp (fallback)"
    }

    fn supported(&self, hw: &HardwareProfile) -> bool {
        release::suffix(&hw.os, &hw.arch, &release::Flavor::Cpu).is_some()
    }

    fn can_serve(&self, m: &ModelEntry) -> bool {
        m.gguf().is_some()
    }

    fn installed(&self) -> bool {
        install::installed_server().is_some()
    }

    async fn runtime_download(&self, hw: &HardwareProfile) -> Result<Option<RuntimeDownload>, String> {
        if self.installed() {
            return Ok(None);
        }
        let (tag, _, assets) = release::latest_for(hw).await?;
        Ok(Some(RuntimeDownload {
            what: format!("llama.cpp {tag}"),
            bytes: assets.iter().map(|a| a.size).sum(),
            source: "github.com/ggml-org/llama.cpp".into(),
        }))
    }

    async fn install_runtime(&self, hw: &HardwareProfile, on_stage: StageFn<'_>, cancel: &AtomicBool) -> Result<(), String> {
        let cb = |p: Progress| on_stage("llama.cpp runtime", p);
        install::install(hw, &cb, cancel).await.map(|_| ())
    }

    async fn provision(&self, job: &Job<'_>, on_stage: StageFn<'_>, cancel: &AtomicBool) -> Result<(), String> {
        for m in std::iter::once(job.chat).chain(embedding_for(job)) {
            let src = m.gguf().ok_or_else(|| format!("{} has no GGUF source", m.id))?;
            let cb = |p: Progress| on_stage(&m.name, p);
            download(&src, &paths::models_dir(), &cb, cancel).await.map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    async fn start(&self, job: &Job<'_>) -> Result<LocalAi, String> {
        process::reap_stale();
        let exe = install::installed_server().ok_or("llama-server is not installed")?;
        let model = model_path(job.chat).ok_or("model has no GGUF source")?;
        let needed = job.chat.required_mb(4096);
        let spec = ServerSpec {
            exe,
            model,
            alias: job.chat.id.clone(),
            ctx: job.catalog.context_for(job.chat, job.hw),
            gpu_layers: job.hw.gpu_offload(needed).then_some(99),
            embedding: false,
        };
        let chat = server::spawn(&spec)?;
        let embed = embedding_for(job)
            .and_then(|e| model_path(e).filter(|p| p.is_file()).map(|p| (e, p)))
            .and_then(|(e, p)| {
                let es = ServerSpec { model: p, alias: e.id.clone(), ctx: EMBED_CTX, embedding: true, ..spec.clone() };
                server::spawn(&es).ok().map(|ep| (ep, e.id.clone()))
            });
        let wait = Duration::from_secs(180);
        if let Err(e) = server::wait_healthy(&chat, wait).await {
            self.stop();
            return Err(e);
        }
        let embed = match embed {
            // A broken embedder must not take chat down with it.
            Some((ep, _)) if server::wait_healthy(&ep, wait).await.is_err() => {
                process::stop(ep.port);
                None
            }
            other => other,
        };
        Ok(LocalAi {
            backend: self.id(),
            model_id: job.chat.id.clone(),
            chat,
            embed: embed.as_ref().map(|(ep, _): &(Endpoint, String)| *ep),
            embed_model: embed.map(|(_, id)| id),
        })
    }

    fn stop(&self) {
        process::stop_all();
    }
}

/// Convenience for the manager: is `catalog` able to serve anything here?
pub fn has_models(catalog: &Catalog) -> bool {
    catalog.models.iter().any(|m| m.gguf().is_some())
}
