//! Orchestration: pick a backend and a model, provision, start, publish.
//!
//! Everything here goes through [`RuntimeBackend`]; the wizard and the
//! startup hook never know which runtime is underneath.

use super::backend::{Job, LocalAi, RuntimeBackend, StageFn};
use super::catalog::{Catalog, ModelEntry};
use super::hardware::HardwareProfile;
use super::lemonade::LemonadeBackend;
use super::llamacpp::LlamaCppBackend;
use super::recipe::{plan_for, Recipe, RuntimePlan};
use super::unsloth::UnslothMlxBackend;
use super::Config;
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::Duration;

/// Backends that count as "the user already has one": Lemonade, LM Studio, Ollama.
const FOREIGN_PORTS: [u16; 3] = [13305, 1234, 11434];

static ACTIVE: Mutex<Option<LocalAi>> = Mutex::new(None);

pub fn active() -> Option<LocalAi> {
    ACTIVE.lock().unwrap().clone()
}

/// Backends in priority order: Lemonade, Unsloth-MLX (stub), llama.cpp (fallback).
pub fn backends() -> Vec<Box<dyn RuntimeBackend>> {
    vec![Box::new(LemonadeBackend), Box::new(UnslothMlxBackend), Box::new(LlamaCppBackend)]
}

pub fn backend_by_id(id: &str) -> Option<Box<dyn RuntimeBackend>> {
    backends().into_iter().find(|b| b.id() == id)
}

/// The user's choice if it can run here, else the first supported backend.
pub fn select_backend(hw: &HardwareProfile, preferred: Option<&str>) -> Box<dyn RuntimeBackend> {
    let chosen = preferred.and_then(backend_by_id).filter(|b| b.supported(hw));
    chosen
        .or_else(|| backends().into_iter().find(|b| b.supported(hw)))
        .unwrap_or_else(|| Box::new(LlamaCppBackend))
}

/// Which recipes this machine can use. ROCm is claimed only where a ROCm tool
/// actually sees the GPU.
pub fn runtime_plan(hw: &HardwareProfile) -> RuntimePlan {
    plan_for(hw, super::gpu_probes::rocm_visible())
}

/// The wizard's answer: what will be installed and why.
#[derive(Debug, Clone)]
pub struct Proposal {
    pub model: Option<ModelEntry>,
    /// The recipe the model runs under (shown as the "recommended recipe").
    pub recipe: Option<Recipe>,
    pub context: u64,
    /// Every servable chat model with whether it fits, best first.
    pub choices: Vec<(ModelEntry, bool)>,
}

/// Recommend (or honour `selected`) for `backend` on `hw`.
pub fn propose(
    backend: &dyn RuntimeBackend,
    hw: &HardwareProfile,
    catalog: &Catalog,
    plan: &RuntimePlan,
    selected: Option<&str>,
) -> Proposal {
    let usable = |m: &ModelEntry| backend.can_serve(m);
    let picked = selected
        .and_then(|id| catalog.get(id))
        .filter(|m| usable(m))
        .or_else(|| catalog.recommend(hw, plan, &usable));
    Proposal {
        model: picked.cloned(),
        recipe: picked.and_then(|m| plan.recipes.iter().copied().find(|r| r.family() == m.recipe)),
        context: picked.map(|m| catalog.context_for(m, hw)).unwrap_or(0),
        choices: catalog.choices(hw, plan, &usable).into_iter().map(|(m, f)| (m.clone(), f)).collect(),
    }
}

/// Download the runtime if missing (the caller has the user's consent) and
/// then the models.
pub async fn provision(
    backend: &dyn RuntimeBackend,
    job: &Job<'_>,
    on_stage: StageFn<'_>,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if !backend.installed() {
        backend.install_runtime(job.hw, on_stage, cancel).await?;
    }
    backend.provision(job, on_stage, cancel).await
}

/// Start serving and remember it as the active instance.
pub async fn start(backend: &dyn RuntimeBackend, job: &Job<'_>) -> Result<LocalAi, String> {
    let ai = backend.start(job).await?;
    *ACTIVE.lock().unwrap() = Some(ai.clone());
    Ok(ai)
}

pub fn stop() {
    if let Some(ai) = ACTIVE.lock().unwrap().take() {
        if let Some(b) = backend_by_id(ai.backend) {
            b.stop();
        }
    }
    super::process::stop_all();
}

/// Make the local server the process-wide default backend. Everything that
/// speaks to "Lemonade" reads `LEMONADE_URL`, and the Akashic proxy chains in
/// front of it at startup.
pub fn publish_env(ai: &LocalAi) {
    std::env::set_var("LEMONADE_URL", ai.chat.root_url());
    if let Some(e) = &ai.embed {
        std::env::set_var("LOCAL_AI_EMBED_URL", e.base_url());
    }
    if let Some(m) = &ai.embed_model {
        std::env::set_var("LOCAL_AI_EMBED_MODEL", m);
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

/// Startup hook: start the local AI when it was set up and nothing else is
/// serving, and publish its URL. Blocking; call before the Akashic proxy is
/// routed. Returns `None` (silently) whenever it should stay out of the way,
/// and never downloads anything.
pub fn autostart() -> Option<LocalAi> {
    let cfg = Config::load();
    let model_id = cfg.model.clone().filter(|_| cfg.enabled && cfg.provisioned)?;
    if other_backend_present() {
        return None;
    }
    let catalog = Catalog::load();
    let hw = super::hardware::detect();
    let backend = select_backend(&hw, cfg.backend.as_deref());
    let chat = catalog.get(&model_id).filter(|m| backend.can_serve(m))?;
    if !backend.installed() {
        return None;
    }
    let plan = runtime_plan(&hw);
    let job = Job { hw: &hw, catalog: &catalog, plan: &plan, chat };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    match rt.block_on(start(backend.as_ref(), &job)) {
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
    chat(ai, prompt, 160).await
}

/// One non-streaming chat completion against the active local model.
pub async fn chat(ai: &LocalAi, prompt: &str, max_tokens: u32) -> Result<String, String> {
    let body = serde_json::json!({
        "model": ai.model_id,
        "messages": [{"role": "user", "content": prompt}],
        "max_tokens": max_tokens,
        "temperature": 0.2,
        // Reasoning models (Qwen3) otherwise spend the whole budget thinking.
        "chat_template_kwargs": {"enable_thinking": false}
    });
    let resp: serde_json::Value = reqwest::Client::new()
        .post(format!("{}/chat/completions", ai.chat.base_url()))
        .json(&body)
        .timeout(Duration::from_secs(300))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let msg = resp.pointer("/choices/0/message").ok_or_else(|| format!("unexpected response: {resp}"))?;
    let text = |k: &str| msg.get(k).and_then(|c| c.as_str()).map(str::trim).filter(|s| !s.is_empty());
    text("content")
        .or_else(|| text("reasoning_content"))
        .map(str::to_string)
        .ok_or_else(|| format!("empty reply: {resp}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ai::local_runtime::hardware::{GpuInfo, GpuVendor};

    fn hw(os: &str, arch: &str) -> HardwareProfile {
        HardwareProfile {
            os: os.into(),
            arch: arch.into(),
            cpu_cores: 8,
            total_ram_mb: 32768,
            free_ram_mb: 8000,
            gpus: vec![GpuInfo { vendor: GpuVendor::Amd, name: "Radeon".into(), vram_mb: 8192, unified: false }],
            npu: None,
        }
    }

    #[test]
    fn lemonade_is_primary_and_llamacpp_the_fallback() {
        assert_eq!(select_backend(&hw("windows", "x86_64"), None).id(), "lemonade");
        assert_eq!(select_backend(&hw("macos", "aarch64"), None).id(), "lemonade");
        // No Lemonade build for Intel Macs: the generic fallback takes over.
        assert_eq!(select_backend(&hw("macos", "x86_64"), None).id(), "llamacpp");
    }

    #[test]
    fn user_choice_is_honoured_only_when_supported() {
        assert_eq!(select_backend(&hw("linux", "x86_64"), Some("llamacpp")).id(), "llamacpp");
        assert_eq!(select_backend(&hw("linux", "x86_64"), Some("unsloth-mlx")).id(), "lemonade", "stub never selected");
        assert_eq!(select_backend(&hw("linux", "x86_64"), Some("nope")).id(), "lemonade");
    }

    #[test]
    fn proposal_follows_the_backend_and_honours_selection() {
        let (h, c) = (hw("linux", "x86_64"), Catalog::bundled());
        let plan = plan_for(&h, true);
        let lem = propose(&LemonadeBackend, &h, &c, &plan, None);
        assert_eq!(lem.model.as_ref().unwrap().id, "qwen3-14b");
        assert_eq!(lem.recipe, Some(Recipe::LlamaRocm));
        let lc = propose(&LlamaCppBackend, &h, &c, &plan, None);
        assert_eq!(lc.model.as_ref().unwrap().id, "qwen2.5-coder-14b");
        let pick = propose(&LemonadeBackend, &h, &c, &plan, Some("qwen3-0.6b"));
        assert_eq!(pick.model.unwrap().id, "qwen3-0.6b");
        let bad = propose(&LemonadeBackend, &h, &c, &plan, Some("qwen2.5-coder-7b"));
        assert_eq!(bad.model.unwrap().id, "qwen3-14b", "a model Lemonade cannot serve is ignored");
    }
}
