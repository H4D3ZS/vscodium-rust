// Local AI setup: state and background work for the first-run wizard and the
// Settings > Local AI card. The UI never blocks: every action runs on its own
// thread, writes progress into `Shared`, and the 250 ms tick re-renders.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use vscode_rust_app::domain::ai::local_runtime::{
    self as lr,
    backend::{Job, RuntimeDownload},
    catalog::{Catalog, ModelEntry},
    hardware::HardwareProfile,
    manager,
    recipe::RuntimePlan,
    Config,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Detecting,
    /// Hardware known; the user is choosing.
    Choose,
    Installing,
    Starting,
    Running,
    Failed(String),
}

pub struct Shared {
    pub phase: Phase,
    pub hw: Option<HardwareProfile>,
    pub plan: Option<RuntimePlan>,
    pub catalog: Catalog,
    /// `lemonade` or `llamacpp`.
    pub backend_id: String,
    /// What installing the runtime would download; `None` when installed.
    pub runtime: Option<RuntimeDownload>,
    pub free_disk: Option<u64>,
    /// What is being fetched ("Lemonade Server", a model name).
    pub stage: String,
    pub verifying: bool,
    pub done: u64,
    pub total: u64,
    pub testing: bool,
    pub reply: Option<String>,
    /// (base URL root, model id) set when the server comes up; taken by the app.
    pub started: Option<(String, String)>,
}

#[derive(Clone)]
pub struct LocalAiState {
    pub open: bool,
    pub advanced: bool,
    pub selected: Option<String>,
    pub shared: Arc<Mutex<Shared>>,
    cancel: Arc<AtomicBool>,
    first_run_checked: bool,
}

impl Default for LocalAiState {
    fn default() -> Self {
        let phase = if manager::active().is_some() { Phase::Running } else { Phase::Idle };
        Self {
            open: false,
            advanced: false,
            selected: None,
            shared: Arc::new(Mutex::new(Shared {
                phase,
                hw: None,
                plan: None,
                catalog: Catalog::bundled(),
                backend_id: String::new(),
                runtime: None,
                free_disk: None,
                stage: String::new(),
                verifying: false,
                done: 0,
                total: 0,
                testing: false,
                reply: None,
                started: None,
            })),
            cancel: Arc::new(AtomicBool::new(false)),
            first_run_checked: false,
        }
    }
}

/// Run `f`'s future to completion on a throwaway thread with its own runtime.
fn spawn_async<F, Fut>(f: F)
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()>,
{
    std::thread::spawn(move || {
        if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
            rt.block_on(f());
        }
    });
}

fn update(shared: &Mutex<Shared>, f: impl FnOnce(&mut Shared)) {
    f(&mut shared.lock().unwrap_or_else(|e| e.into_inner()));
}

impl LocalAiState {
    pub fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Any background work in flight (keeps the UI ticking).
    pub fn is_busy(&self) -> bool {
        let s = self.lock();
        s.testing || matches!(s.phase, Phase::Detecting | Phase::Installing | Phase::Starting)
    }

    /// Show the wizard (also the entry point from Settings).
    pub fn open_wizard(&mut self) {
        self.open = true;
        if self.lock().hw.is_none() && self.lock().phase != Phase::Detecting {
            self.detect(None);
        }
    }

    /// Open on first launch when nothing answers and setup never happened.
    /// `server_unreachable` comes from the readiness checks.
    pub fn maybe_open_first_run(&mut self, server_unreachable: bool) {
        if self.first_run_checked || !server_unreachable {
            return;
        }
        self.first_run_checked = true;
        if lr::needs_first_run(true, &Config::load()) {
            self.open_wizard();
        }
    }

    pub fn dismiss(&mut self) {
        self.open = false;
        let mut cfg = Config::load();
        if cfg.model.is_none() {
            cfg.setup_dismissed = true;
            let _ = cfg.save();
        }
    }

    /// Probe hardware, plan the recipe, and ask the backend what it would
    /// download. `backend` overrides the saved preference (the Advanced toggle).
    fn detect(&self, backend: Option<String>) {
        self.lock().phase = Phase::Detecting;
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let hw = lr::hardware::detect();
            let plan = manager::runtime_plan(&hw);
            let pref = backend.or_else(|| Config::load().backend);
            let be = manager::select_backend(&hw, pref.as_deref());
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()
                .and_then(|rt| rt.block_on(be.runtime_download(&hw)).ok().flatten());
            let disk = lr::paths::free_disk_bytes(&lr::paths::models_dir());
            let catalog = Catalog::load();
            update(&shared, |s| {
                s.phase = if manager::active().is_some() { Phase::Running } else { Phase::Choose };
                (s.hw, s.plan, s.catalog) = (Some(hw), Some(plan), catalog);
                (s.backend_id, s.runtime, s.free_disk) = (be.id().to_string(), runtime, disk);
            });
        });
    }

    /// Switch between Lemonade and the llama.cpp fallback.
    pub fn toggle_backend(&mut self) {
        let next = if self.lock().backend_id == "lemonade" { "llamacpp" } else { "lemonade" };
        self.selected = None;
        self.detect(Some(next.to_string()));
    }

    /// The model the wizard will install: the user's pick, else the recommendation.
    pub fn effective_choice(&self) -> Option<ModelEntry> {
        let s = self.lock();
        let (hw, plan) = (s.hw.as_ref()?, s.plan.as_ref()?);
        let be = manager::backend_by_id(&s.backend_id)?;
        manager::propose(be.as_ref(), hw, &s.catalog, plan, self.selected.as_deref()).model
    }

    /// Download what is missing (the click on "Download and start" is the
    /// user's consent), start the server and save the choice.
    pub fn install_and_start(&mut self) {
        let Some(model) = self.effective_choice() else { return };
        self.cancel.store(false, Ordering::Relaxed);
        let (shared, cancel) = (self.shared.clone(), self.cancel.clone());
        let (hw, plan, catalog, backend_id) = {
            let mut s = self.lock();
            s.phase = Phase::Installing;
            s.reply = None;
            let (Some(hw), Some(plan)) = (s.hw.clone(), s.plan.clone()) else { return };
            (hw, plan, s.catalog.clone(), s.backend_id.clone())
        };
        spawn_async(move || async move {
            let Some(backend) = manager::backend_by_id(&backend_id) else { return };
            let job = Job { hw: &hw, catalog: &catalog, plan: &plan, chat: &model };
            let on_stage = |stage: &str, p: lr::download::Progress| {
                update(&shared, |s| {
                    s.stage = stage.to_string();
                    s.verifying = p.phase == lr::download::Phase::Verifying;
                    (s.done, s.total) = (p.downloaded, p.total);
                });
            };
            if let Err(e) = manager::provision(backend.as_ref(), &job, &on_stage, &cancel).await {
                let cancelled = cancel.load(Ordering::Relaxed) || e.contains("cancelled");
                update(&shared, |s| s.phase = if cancelled { Phase::Choose } else { Phase::Failed(e) });
                return;
            }
            update(&shared, |s| s.phase = Phase::Starting);
            match manager::start(backend.as_ref(), &job).await {
                Ok(ai) => {
                    manager::publish_env(&ai);
                    let cfg = Config {
                        model: Some(model.id.clone()),
                        backend: Some(backend_id.clone()),
                        provisioned: true,
                        enabled: true,
                        setup_dismissed: false,
                    };
                    let _ = cfg.save();
                    update(&shared, |s| {
                        s.started = Some((ai.chat.root_url(), ai.model_id.clone()));
                        s.phase = Phase::Running;
                    });
                }
                Err(e) => update(&shared, |s| s.phase = Phase::Failed(e)),
            }
        });
    }

    pub fn cancel_download(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn test_chat(&self) {
        let Some(ai) = manager::active() else { return };
        update(&self.shared, |s| {
            s.testing = true;
            s.reply = None;
        });
        let shared = self.shared.clone();
        spawn_async(move || async move {
            let r = manager::test_chat(&ai, "Say hello in five words.").await;
            update(&shared, |s| {
                s.testing = false;
                s.reply = Some(r.unwrap_or_else(|e| format!("Error: {e}")));
            });
        });
    }

    /// Stop the servers and keep them off at next launch.
    pub fn stop_and_disable(&self) {
        std::thread::spawn(manager::stop);
        let mut cfg = Config::load();
        cfg.enabled = false;
        let _ = cfg.save();
        update(&self.shared, |s| {
            s.phase = Phase::Choose;
            s.reply = None;
        });
    }

    /// Endpoint and model to adopt now that the local server is up (once).
    pub fn take_started(&self) -> Option<(String, String)> {
        self.lock().started.take()
    }

    pub fn progress_fraction(&self) -> f32 {
        let s = self.lock();
        if s.total == 0 {
            0.0
        } else {
            (s.done as f32 / s.total as f32).clamp(0.0, 1.0)
        }
    }
}

pub fn fmt_gb(mb: u64) -> String {
    format!("{:.1} GB", mb as f64 / 1024.0)
}

pub fn fmt_bytes(b: u64) -> String {
    if b >= 1 << 30 {
        format!("{:.2} GB", b as f64 / (1u64 << 30) as f64)
    } else {
        format!("{} MB", b >> 20)
    }
}
