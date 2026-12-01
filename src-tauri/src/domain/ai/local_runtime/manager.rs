//! Orchestration: provision (download), start, publish, test.

use super::catalog::{Catalog, ModelEntry};
use super::download::{download, Progress, ProgressFn};
use super::hardware::HardwareProfile;
use super::server::{self, RunningServer, ServerSpec};
use super::{install, paths, Config};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::Duration;

/// Backends that count as "the user already has one": Lemonade, LM Studio, Ollama.
const FOREIGN_PORTS: [u16; 3] = [13305, 1234, 11434];
const EMBED_CTX: u64 = 2048;

/// What is running, for the UI and for the default-backend hook.
#[derive(Debug, Clone)]
pub struct LocalAi {
    pub model_id: String,
    pub chat: RunningServer,
    pub embed: Option<RunningServer>,
}

static ACTIVE: Mutex<Option<LocalAi>> = Mutex::new(None);

pub fn active() -> Option<LocalAi> {
    ACTIVE.lock().unwrap().clone()
}

/// Progress callback with the artifact being fetched ("llama.cpp", model name).
pub type StageFn<'a> = &'a (dyn Fn(&str, Progress) + Send + Sync);

fn model_path(m: &ModelEntry) -> PathBuf {
    paths::models_dir().join(&m.file)
}

/// Whether the runtime and the files for `chat` (and embeddings) are on disk.
pub fn is_provisioned(catalog: &Catalog, chat: &ModelEntry) -> bool {
    install::installed_server().is_some()
        && model_path(chat).is_file()
        && catalog.embedding().map(|e| model_path(e).is_file()).unwrap_or(true)
}

/// Bytes still to download for `chat` (runtime excluded: its size depends on
/// the release picked at install time).
pub fn bytes_needed(catalog: &Catalog, chat: &ModelEntry) -> u64 {
    let missing = |m: &ModelEntry| if model_path(m).is_file() { 0 } else { m.size_bytes };
    missing(chat) + catalog.embedding().map(missing).unwrap_or(0)
}

/// Download whatever is missing: the llama.cpp runtime, the chat model, the
/// embedding model.
pub async fn provision(
    catalog: &Catalog,
    chat: &ModelEntry,
    hw: &HardwareProfile,
    on_stage: StageFn<'_>,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if install::installed_server().is_none() {
        let cb = |p: Progress| on_stage("llama.cpp runtime", p);
        install::install(hw, &cb, cancel).await?;
    }
    let wanted = std::iter::once(chat).chain(catalog.embedding());
    for m in wanted {
        let name = m.name.clone();
        let cb = |p: Progress| on_stage(&name, p);
        let cb: ProgressFn = &cb;
        download(m, &paths::models_dir(), cb, cancel).await.map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Start the chat server (and the embedding server) and wait until healthy.
pub async fn start(catalog: &Catalog, chat: &ModelEntry, hw: &HardwareProfile) -> Result<LocalAi, String> {
    server::reap_stale();
    let exe = install::installed_server().ok_or("llama-server is not installed")?;
    let spec = ServerSpec {
        exe: exe.clone(),
        model: model_path(chat),
        alias: chat.id.clone(),
        ctx: catalog.context_for(chat, hw),
        gpu_layers: hw.gpu_offload(chat.required_mb(4096)).then_some(99),
        embedding: false,
    };
    let chat_srv = server::spawn(&spec)?;
    let embed_srv = match catalog.embedding().filter(|e| model_path(e).is_file()) {
        Some(e) => {
            let es = ServerSpec { model: model_path(e), alias: e.id.clone(), ctx: EMBED_CTX, embedding: true, ..spec };
            server::spawn(&es).ok()
        }
        None => None,
    };
    let wait = Duration::from_secs(180);
    if let Err(e) = server::wait_healthy(&chat_srv, wait).await {
        server::stop(&chat_srv);
        embed_srv.iter().for_each(server::stop);
        return Err(e);
    }
    if let Some(es) = &embed_srv {
        // A broken embedder must not take chat down with it.
        if server::wait_healthy(es, wait).await.is_err() {
            server::stop(es);
        }
    }
    let ai = LocalAi { model_id: chat.id.clone(), chat: chat_srv, embed: embed_srv };
    *ACTIVE.lock().unwrap() = Some(ai.clone());
    Ok(ai)
}

pub fn stop() {
    *ACTIVE.lock().unwrap() = None;
    server::stop_all();
}

/// Make the local server the process-wide default backend. Everything that
/// speaks to "Lemonade" reads `LEMONADE_URL`, and the Akashic proxy chains in
/// front of it at startup.
pub fn publish_env(ai: &LocalAi) {
    std::env::set_var("LEMONADE_URL", ai.chat.root_url());
    if let Some(e) = &ai.embed {
        std::env::set_var("LOCAL_AI_EMBED_URL", e.base_url());
    }
}

fn port_open(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok()
}

/// Has the user configured or started some other backend?
pub fn other_backend_present() -> bool {
    let set = |k: &str| std::env::var(k).map(|v| !v.trim().is_empty()).unwrap_or(false);
    set("LEMONADE_URL") || set("OPENAI_BASE_URL") || FOREIGN_PORTS.iter().any(|p| port_open(*p))
}

/// Startup hook: start the local AI when it is set up and nothing else is
/// serving, and publish its URL. Blocking; call before the Akashic proxy is
/// routed. Returns `None` (silently) whenever it should stay out of the way.
pub fn autostart() -> Option<LocalAi> {
    let cfg = Config::load();
    let model_id = cfg.model.clone().filter(|_| cfg.enabled)?;
    if other_backend_present() {
        return None;
    }
    let catalog = Catalog::load();
    let chat = catalog.get(&model_id)?;
    if !is_provisioned(&catalog, chat) {
        return None;
    }
    let hw = super::hardware::detect();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    match rt.block_on(start(&catalog, chat, &hw)) {
        Ok(ai) => {
            publish_env(&ai);
            Some(ai)
        }
        Err(e) => {
            eprintln!("[local-ai] could not start: {e}");
            None
        }
    }
}

/// One non-streaming chat completion, for the wizard's "test chat" button.
pub async fn test_chat(ai: &LocalAi, prompt: &str) -> Result<String, String> {
    let body = serde_json::json!({
        "model": ai.model_id,
        "messages": [{"role": "user", "content": prompt}],
        "max_tokens": 64,
        "temperature": 0.2
    });
    let resp: serde_json::Value = reqwest::Client::new()
        .post(format!("{}/chat/completions", ai.chat.base_url()))
        .json(&body)
        .timeout(Duration::from_secs(120))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    resp.pointer("/choices/0/message/content")
        .and_then(|c| c.as_str())
        .map(|s| s.trim().to_string())
        .ok_or_else(|| format!("unexpected response: {resp}"))
}
