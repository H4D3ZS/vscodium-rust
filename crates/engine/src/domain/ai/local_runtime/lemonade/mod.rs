//! Primary backend: a private Lemonade (`lemond`) instance.
//!
//! Lemonade owns model storage, backend selection (ROCm / Vulkan / CUDA /
//! Metal / CPU, Ryzen AI hybrid) and serving; this module installs it (with
//! consent), starts it on the port the IDE already expects (13305 when free),
//! and drives `/v1/install`, `/v1/pull` and `/v1/load`.

pub mod client;
pub mod install;
pub mod pins;

use super::backend::{Endpoint, Job, LocalAi, RuntimeBackend, RuntimeDownload, StageFn};
use super::catalog::ModelEntry;
use super::download::Progress;
use super::hardware::HardwareProfile;
use super::{paths, process};
use async_trait::async_trait;
use client::{backend_state, LemonadeClient};
use serde_json::Value;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The port the IDE's Lemonade consumers default to.
const DEFAULT_PORT: u16 = 13305;
static PORT: Mutex<Option<u16>> = Mutex::new(None);

pub struct LemonadeBackend;

/// Which backend of `recipe` to use: `preferred` if supported, else the
/// server's own `default_backend`, else the first supported one.
pub fn pick_backend(system_info: &Value, recipe: &str, preferred: Option<&str>) -> Option<String> {
    let ok = |b: &str| backend_state(system_info, recipe, b).is_some_and(|s| s != "unsupported");
    if let Some(p) = preferred.filter(|p| ok(p)) {
        return Some(p.to_string());
    }
    let default = system_info.pointer(&format!("/recipes/{recipe}/default_backend")).and_then(Value::as_str);
    if let Some(d) = default.filter(|d| ok(d)) {
        return Some(d.to_string());
    }
    let backends = system_info.pointer(&format!("/recipes/{recipe}/backends"))?.as_object()?;
    backends.keys().find(|b| ok(b)).cloned()
}

/// The backend a catalog model runs on, given what this server supports.
fn backend_for(sys: &Value, job: &Job<'_>, m: &ModelEntry) -> Option<String> {
    let preferred = job.plan.recipes.iter().find(|r| r.family() == m.recipe).and_then(|r| r.llamacpp_backend());
    pick_backend(sys, &m.recipe, preferred)
}

/// Install `m`'s recipe backend when Lemonade says it is installable (once
/// per backend per run: `done` remembers what this run already installed).
async fn ensure_backend(
    c: &LemonadeClient,
    sys: &Value,
    job: &Job<'_>,
    m: &ModelEntry,
    done: &mut Vec<(String, String)>,
) -> Result<(), String> {
    let backend = backend_for(sys, job, m).ok_or_else(|| format!("this machine cannot run the {} recipe", m.recipe))?;
    let key = (m.recipe.clone(), backend.clone());
    if done.contains(&key) {
        return Ok(());
    }
    if matches!(backend_state(sys, &m.recipe, &backend).as_deref(), Some("installable" | "update_required")) {
        c.install_backend(&m.recipe, &backend).await?;
    }
    done.push(key);
    Ok(())
}

/// Chat model plus the embedding model, when the catalog has one.
fn wanted<'a>(job: &Job<'a>) -> Vec<&'a ModelEntry> {
    let usable = |m: &ModelEntry| !m.lemonade.is_empty();
    std::iter::once(job.chat).chain(job.catalog.embedding(job.plan, &usable)).collect()
}

async fn pull_all(c: &LemonadeClient, job: &Job<'_>, on_stage: StageFn<'_>, cancel: &AtomicBool) -> Result<(), String> {
    let sys = c.system_info().await.unwrap_or(Value::Null);
    let mut done = Vec::new();
    for m in wanted(job) {
        ensure_backend(c, &sys, job, m, &mut done).await?;
        let cb = |p: Progress| on_stage(&m.name, p);
        c.pull(&m.lemonade, &cb, cancel).await?;
    }
    Ok(())
}

async fn load_all(c: &LemonadeClient, job: &Job<'_>, port: u16) -> Result<LocalAi, String> {
    let sys = c.system_info().await.unwrap_or(Value::Null);
    let mut embed_model = None;
    for m in wanted(job) {
        let backend = backend_for(&sys, job, m);
        let ctx = (m.kind == super::catalog::ModelKind::Chat).then(|| job.catalog.context_for(m, job.hw));
        let llama_backend = backend.as_deref().filter(|_| m.recipe == "llamacpp");
        c.load(&m.lemonade, ctx, llama_backend).await?;
        if m.kind == super::catalog::ModelKind::Embedding {
            embed_model = Some(m.lemonade.clone());
        }
    }
    let ep = Endpoint { port };
    Ok(LocalAi {
        backend: "lemonade",
        model_id: job.chat.lemonade.clone(),
        chat: ep,
        embed: embed_model.as_ref().map(|_| ep),
        embed_model,
    })
}

fn current_port() -> Option<u16> {
    PORT.lock().unwrap().filter(|p| process::running(*p))
}

/// Write the settings we own into `config.json` (the rest stays default).
fn write_config(dir: &std::path::Path) -> Result<(), String> {
    let path = dir.join("config.json");
    let mut cfg: Value = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Object(Default::default()));
    cfg["models_dir"] = Value::String(paths::models_dir().to_string_lossy().into_owned());
    std::fs::create_dir_all(paths::models_dir()).map_err(|e| e.to_string())?;
    std::fs::write(path, serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Start `lemond` (or reuse ours) and wait for `/v1/health`.
async fn ensure_running() -> Result<u16, String> {
    if let Some(p) = current_port() {
        return Ok(p);
    }
    process::reap_stale();
    let exe = install::installed_lemond().ok_or("Lemonade is not installed")?;
    let dir = exe.parent().ok_or("bad lemond path")?.to_path_buf();
    write_config(&dir)?;
    let port = process::port_or_free(DEFAULT_PORT).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg(&dir).args(["--port", &port.to_string()]).current_dir(&dir);
    process::spawn(cmd, port)?;
    let c = LemonadeClient::new(&Endpoint { port }.root_url());
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(90) {
        if process::exited(port) {
            return Err(format!("lemond exited during startup:\n{}", process::log_tail(port)));
        }
        if c.health().await.is_ok() {
            *PORT.lock().unwrap() = Some(port);
            return Ok(port);
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    process::stop(port);
    Err(format!("lemond did not answer in 90s:\n{}", process::log_tail(port)))
}

/// Ask `lemond` to unload models and exit (it owns llama-server children, so a
/// plain kill would orphan them), then make sure it is gone.
fn shutdown_blocking(port: u16) {
    use std::io::{Read, Write};
    let req = "POST /internal/shutdown HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
    if let Ok(mut s) = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(1)) {
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = s.write_all(req.as_bytes());
        let _ = s.read(&mut [0u8; 256]);
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while process::running(port) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    process::stop(port);
}

#[async_trait]
impl RuntimeBackend for LemonadeBackend {
    fn id(&self) -> &'static str {
        "lemonade"
    }

    fn label(&self) -> &'static str {
        "Lemonade"
    }

    fn supported(&self, hw: &HardwareProfile) -> bool {
        install::embeddable_suffix(&hw.os, &hw.arch).is_some()
    }

    fn can_serve(&self, m: &ModelEntry) -> bool {
        !m.lemonade.is_empty()
    }

    fn installed(&self) -> bool {
        install::installed_lemond().is_some()
    }

    async fn runtime_download(&self, hw: &HardwareProfile) -> Result<Option<RuntimeDownload>, String> {
        if self.installed() {
            return Ok(None);
        }
        let (tag, asset) = install::pinned_embeddable(hw)?;
        Ok(Some(RuntimeDownload {
            what: format!("Lemonade Server {tag}"),
            bytes: asset.size,
            source: "github.com/lemonade-sdk/lemonade".into(),
        }))
    }

    async fn install_runtime(&self, hw: &HardwareProfile, on_stage: StageFn<'_>, cancel: &AtomicBool) -> Result<(), String> {
        let cb = |p: Progress| on_stage("Lemonade Server", p);
        install::install(hw, &cb, cancel).await.map(|_| ())
    }

    async fn provision(&self, job: &Job<'_>, on_stage: StageFn<'_>, cancel: &AtomicBool) -> Result<(), String> {
        let port = ensure_running().await?;
        pull_all(&LemonadeClient::new(&Endpoint { port }.root_url()), job, on_stage, cancel).await
    }

    async fn start(&self, job: &Job<'_>) -> Result<LocalAi, String> {
        let port = ensure_running().await?;
        load_all(&LemonadeClient::new(&Endpoint { port }.root_url()), job, port).await
    }

    fn stop(&self) {
        if let Some(port) = PORT.lock().unwrap().take() {
            shutdown_blocking(port);
        }
        process::stop_all();
    }
}

#[cfg(test)]
mod tests;
