pub mod app_state;
pub mod commands;
pub mod domain;
pub mod editor;
pub mod engine;
pub mod engine_events;
pub mod panels;
pub mod state;
pub mod terminal_ansi;
pub mod terminal_pty;
pub mod terminal_sh;
pub mod theme;
pub mod ui;

use app_state::HadesNativeState;
use gpui_kit::*;

pub struct HadesAppView {
    pub state: HadesNativeState,
    pub focus_handle: FocusHandle,
    pub editor: Entity<gpui_kit::component::input::EditorState>,
    pub search: panels::SearchState,
    pub diff_viewer: panels::DiffViewerState,
    pub quick_open: ui::QuickOpenState,
    pub input_box: ui::InputBoxState,
    pub registry: panels::PanelRegistry,
    pub commands: commands::CommandRegistry,
    frames: panels::live_frame::FrameRetainer,
    pub _tick_task: Task<()>,
    pub _model_poll_task: Task<()>,
    completion_gen: u64,
    /// Bumped on every edit/cursor move; a pending ghost-text request only lands if it still matches.
    ghost_gen: u64,
    completion_in_flight: bool,
    completion_pending: bool,
    search_gen: u64,
    /// Long-running Metro/Expo dev server for the mobile Build panel, if started.
    pub mobile_dev_server: Option<::engine::domain::mobile::frameworks::DevServer>,
}

impl HadesAppView {
    pub fn new(
        window: &mut Window,
        initial_path: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut state = HadesNativeState::with_initial_path(initial_path);
        // TEMP-DEMO: if a pairing code was handed in via `VSCODIUM_AUTO_PAIRING`,
        // attach to the remote emulator now, before the window opens, and point
        // the UI at the iPhone Emulator sub-tab. The render path also consumes
        // `pending_subtab` as a belt-and-braces fallback.
        match crate::panels::vphone::take_auto_pairing() {
            Some(code) => {
                let _ = std::fs::write(
                    std::env::temp_dir().join("vscodium_auto_pairing_debug.txt"),
                    format!("take_auto_pairing returned Some(code). Length: {}\n", code.len()),
                );
                crate::panels::vphone::attach_from_code(&code);
                state.layout.emulator_subtab = crate::domain::layout::EmulatorSubTab::Vphone;
                state.layout.focused = crate::domain::layout::FocusedPanel::DeviceMirror;
            }
            None => {
                let _ = std::fs::write(
                    std::env::temp_dir().join("vscodium_auto_pairing_debug.txt"),
                    "take_auto_pairing returned None. env var not set or empty.\n",
                );
            }
        }
        let initial_content = state.active_tab().map(|t| t.content()).unwrap_or_default();
        let editor = cx.new(|cx| {
            let mut ed = gpui_kit::component::input::EditorState::new(window, cx).language("rust");
            ed.set_value(initial_content, window, cx);
            ed
        });

        let mut registry = panels::PanelRegistry::new();
        registry.register_primary(panels::ExplorerPanel);
        registry.register_primary(panels::AgentChatPanel);
        registry.register_primary(panels::SearchPanel);
        registry.register_primary(panels::ScmPanel);
        registry.register_primary(panels::DebugPanel);
        registry.register_primary(panels::TestExplorerPanel);
        registry.register_primary(panels::ExtensionsPanel);
        registry.register_primary(panels::TerminalPanel);
        registry.register_primary(panels::MobilePanel);
        registry.register_primary(panels::ApexPanel);
        registry.register_primary(panels::PyTorchStudioPanel);
        registry.register_primary(panels::VisionPanel);
        registry.register_primary(panels::SettingsPanel);
        registry.register_primary(panels::McpStorePanel);
        registry.register_primary(panels::OutlinePanel);
        registry.register_primary(panels::KeybindingsPanel);
        registry.register_primary(panels::CanvasesPanel);
        registry.register_primary(panels::BrowserPanel);
        registry.register_primary(panels::RemotePanel);
        registry.register_primary(panels::TreemapPanel);
        registry.register_primary(panels::BuildStudioPanel);
        registry.register_primary(panels::WhiteboardPanel);
        registry.register_primary(panels::ComputerUsePanel);
        registry.register_primary(panels::AutomationsPanel);
        registry.register_primary(panels::visual::MermaidPanel);
        registry.register_primary(panels::visual::JsonVisualPanel);
        registry.register_primary(panels::re::RePanel);

        registry.register_bottom(panels::TerminalPanel);
        registry.register_bottom(panels::ProblemsPanel);
        registry.register_bottom(panels::OutputPanel);
        registry.register_bottom(panels::DebugConsolePanel);
        registry.register_bottom(panels::LogcatPanel);
        registry.register_bottom(panels::PortsPanel);
        registry.register_bottom(panels::JobsPanel);
        registry.register_bottom(panels::ProposalsPanel);
        registry.register_bottom(panels::EngineLogPanel);

        registry.register_auxiliary(panels::ComposerTab);
        registry.register_auxiliary(panels::AgentStudioTab);
        registry.register_auxiliary(panels::SpecsPanel);
        registry.register_auxiliary(panels::RulesPanel);
        registry.register_auxiliary(panels::KortexPanel);
        registry.register_auxiliary(panels::McpStorePanel);
        registry.register_auxiliary(panels::OutlinePanel);
        registry.register_auxiliary(panels::KeybindingsPanel);
        registry.register_auxiliary(panels::VectorSearchPanel);

        let commands = commands::CommandRegistry::new();

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        // Adaptive tick loop: 60fps (16ms) during active agent reasoning or streaming;
        // drops to low-power cadence (250ms) when idle to eliminate GPU/CPU battery drain.
        let _tick_task = cx.spawn_in(window, async move |this, cx| {
            // Idle heartbeat: when nothing is streaming/changing, re-render at
            // most ~1/s (idle_ticks) instead of 4/s, so the GPU/CPU stay quiet.
            // Any missed update still appears within ~1s; active work renders
            // immediately. Probing drives the 250ms cadence, not 60fps.
            let mut idle_ticks: u32 = 0;
            loop {
                let is_streaming = this.update_in(cx, |app, _window, _cx| {
                    app.state.chat.thinking
                        || app.state.chat.reasoning_active
                        // A vphone guest screen is a live video surface; the
                        // 250ms idle cadence would show it at 4fps.
                        || crate::panels::vphone::ui().streaming
                        // A running Warp block streams output live; drop to the
                        // idle cadence and it would arrive in ~1s lurches.
                        || app.state.terminal.blocks.iter().any(|b| b.is_running)
                }).unwrap_or(false);

                let delay_ms = if is_streaming { 16 } else { 250 };
                cx.background_executor().timer(std::time::Duration::from_millis(delay_ms)).await;

                if this.update_in(cx, |app, _window, cx| {
                    app.poll_auto_save(cx);
                    app.state.flush_chats_if_due();
                    let diagnostics_changed = app.state.sync_lsp_changes();
                    // Host resources refresh on the idle cadence only — the
                    // sample walks the process table, so 4/s would be rude.
                    if idle_ticks % 20 == 0 && app.state.inference_health.visible {
                        crate::ui::inference_health::sample_host_resources(
                            app.state.workspace_or_home(),
                        );
                    }
                    let engine_event = app.state.poll_engine_events()
                        | app.state.poll_edit_proposals();
                    // Scheduled runs. Self-throttled to a few checks a minute
                    // and skipped entirely while a turn is in flight, so this
                    // costs nothing on an idle tick.
                    let automation_started = app.state.run_due_automation().is_some();
                    let changed = app.poll_mobile_dev_server();
                    if let Some((url, model)) = app.state.local_ai.take_started() {
                        app.state.inference_health.endpoint = url;
                        app.state.models.agent_model = model;
                    }
                    let active = engine_event
                        || app.state.local_ai.is_busy()
                        || automation_started
                        || app.state.chat.thinking
                        || app.state.chat.reasoning_active
                        || app.state.inference_health.probing;
                    idle_ticks = idle_ticks.wrapping_add(1);
                    if active || changed || diagnostics_changed || idle_ticks >= 4 {
                        idle_ticks = 0;
                        cx.notify();
                    }
                }).is_err() {
                    return;
                }
            }
        });

        // Initial git status refresh, off the UI thread so startup never blocks
        // on git subprocesses for the restored workspace.
        if state.workspace.is_open {
            let startup_root = state.workspace.root.clone();
            cx.spawn_in(window, async move |this, cx| {
                let snap = cx
                    .background_executor()
                    .spawn(async move {
                        let mut s = crate::panels::scm::ScmState::default();
                        s.refresh(&startup_root);
                        s
                    })
                    .await;
                let _ = this.update_in(cx, |app, _w, cx| {
                    app.state.scm.apply_snapshot(snap);
                    cx.notify();
                });
            })
            .detach();
        }

        // Background Lemonade model poll: fires 2s after launch, with dynamic backoff
        // (30s when connected, 60s when disconnected) to prevent idle network churn.
        let _model_poll_task = cx.spawn_in(window, async move |this, cx| {
            // Short delay so the window is fully up before the first HTTP hit.
            cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
            loop {
                let endpoint = this.update_in(cx, |app, _w, _cx| {
                    if app.state.inference.server_running || app.state.inference.backend == "kortex" {
                        "http://127.0.0.1:8001".to_string()
                    } else {
                        app.state.inference_health.endpoint.clone()
                    }
                }).unwrap_or_else(|_| "http://127.0.0.1:13305".to_string());

                // Mark as probing so the UI shows a spinner.
                let _ = this.update_in(cx, |app, _w, cx| {
                    app.state.inference_health.refresh_probe();
                    cx.notify();
                });

                let endpoint_clone = endpoint.clone();
                let (tx, rx) = tokio::sync::oneshot::channel();
                std::thread::spawn(move || {
                    let res = std::panic::catch_unwind(|| {
                        let models = crate::ui::InferenceHealthState::fetch_models_blocking(
                            &endpoint_clone,
                        );
                        // Same thread, same probe cycle: the readiness checks
                        // need the health endpoint as well as the model list.
                        let health = crate::ui::InferenceHealthState::fetch_health_blocking(
                            &endpoint_clone,
                        );
                        (models, health)
                    })
                    .unwrap_or_else(|_| {
                        (Err("Panic caught during inference probe".to_string()), None)
                    });
                    let _ = tx.send(res);
                });

                let (result, health) = rx
                    .await
                    .unwrap_or_else(|_| (Err("Probe thread dropped".to_string()), None));
                let probe_error = result.as_ref().err().cloned();

                let is_connected = this.update_in(cx, |app, _w, cx| {
                    // Real hardware capacity + active backend identity for this probe cycle.
                    let total_mb =
                        (::engine::gpu_offload::detect_vram_gb().unwrap_or(0.0) * 1024.0)
                            as u64;
                    app.state.inference_health.vram_total_mb = total_mb;
                    app.state.inference_health.backend = if app.state.inference.server_running
                        || app.state.inference.backend == "kortex"
                    {
                        "Kortex".to_string()
                    } else {
                        "Lemonade".to_string()
                    };
                    let connected = match result {
                        Ok((latency_ms, models)) if !models.is_empty() => {
                            app.state.inference_health.apply_fetched_models(latency_ms, models);
                            let ids: Vec<String> = app.state.inference_health.models
                                .iter()
                                .map(|m| m.id.clone())
                                .collect();
                            let local_ggufs: Vec<String> = app.state.models.available
                                .iter()
                                .filter(|m| m.to_lowercase().ends_with(".gguf"))
                                .cloned()
                                .collect();
                            let mut merged = local_ggufs;
                            for id in ids {
                                if !merged.contains(&id) {
                                    merged.push(id);
                                }
                            }
                            for cm in app.state.credentialed_cloud_models() {
                                if !merged.contains(&cm) {
                                    merged.push(cm);
                                }
                            }
                            app.state.models.available = merged;
                            true
                        }
                        Ok((latency_ms, _empty)) => {
                            app.state.inference_health.latency_ms = Some(latency_ms);
                            app.state.inference_health.probing = false;
                            app.state.inference_health.status =
                                crate::ui::InferenceStatus::Connected;
                            true
                        }
                        Err(_) => {
                            app.state.inference_health.status =
                                crate::ui::InferenceStatus::Disconnected;
                            app.state.inference_health.probing = false;
                            // Drop stale listings/metrics rather than showing data from a dead server.
                            app.state.inference_health.models.clear();
                            app.state.inference_health.latency_ms = None;
                            app.state.inference_health.vram_used_mb = 0;
                            false
                        }
                    };
                    // Judge the setup from what this cycle found, so the panel
                    // can say "context is 4096, reload with 32k" instead of
                    // just "disconnected".
                    let workspace_open = app.state.workspace.is_open;
                    app.state.inference_health.update_readiness(
                        connected,
                        probe_error,
                        health,
                        workspace_open,
                    );
                    let unreachable = app.state.inference_health.readiness.iter().any(|c| {
                        c.id == "server"
                            && c.status == ::engine::domain::services::readiness::Status::Fail
                    });
                    app.state.local_ai.maybe_open_first_run(unreachable);
                    cx.notify();
                    connected
                }).unwrap_or(false);

                // Back off when disconnected (60s) vs active (30s)
                let poll_interval = if is_connected { 30 } else { 60 };
                cx.background_executor().timer(std::time::Duration::from_secs(poll_interval)).await;
            }
        });

        Self {
            state,
            focus_handle,
            editor,
            search: panels::SearchState::default(),
            diff_viewer: panels::DiffViewerState::default(),
            quick_open: ui::QuickOpenState::default(),
            input_box: ui::InputBoxState::default(),
            frames: Default::default(),
            registry,
            commands,
            _tick_task,
            _model_poll_task,
            completion_gen: 0,
            ghost_gen: 0,
            completion_in_flight: false,
            completion_pending: false,
            search_gen: 0,
            mobile_dev_server: None,
        }
    }

    /// Fetch live model listings for every keyed BYOK provider on a background
    /// thread (the provider's own /models endpoint via the engine). Results
    /// land in `state.models.byok`; failures surface in `byok_models_error`
    /// instead of silently leaving the picker on hardcoded names.
    fn refresh_byok_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Security policy: cloud listings are unreachable while outbound
        // network is blocked — clear instead of pretending to fetch.
        if self.state.settings.block_outbound_network {
            self.state.models.byok.clear();
            self.state.models.byok_error =
                "Outbound network is blocked (Permissions setting).".to_string();
            cx.notify();
            return;
        }
        let providers: Vec<String> = self
            .state
            .keyed_cloud_providers()
            .into_iter()
            .map(|(id, _)| id.to_string())
            .collect();
        if providers.is_empty() {
            self.state.models.byok.clear();
            self.state.models.byok_error.clear();
            cx.notify();
            return;
        }

        let engine = self.state.ensure_services().state.ai.engine.clone();
        self.state.models.byok_loading = true;
        self.state.models.byok_error.clear();
        cx.notify();

        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send((Vec::new(), format!("runtime: {e}")));
                    return;
                }
            };
            let mut results = Vec::new();
            let mut errors = Vec::new();
            for p in providers {
                match rt.block_on(engine.list_models(&p)) {
                    Ok(models) => results.push((p, models)),
                    Err(e) => errors.push(format!("{p}: {e}")),
                }
            }
            let _ = tx.send((results, errors.join("\n")));
        });

        cx.spawn_in(window, async move |this, cx| {
            let Ok((results, errors)) = rx.await else {
                return;
            };
            let _ = this.update_in(cx, |app, _w, cx| {
                app.state.models.byok_loading = false;
                app.state.models.byok_error = errors;
                for (p, models) in results {
                    if !models.is_empty() {
                        app.state.models.byok.insert(p, models);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Run the workspace text search off the UI thread. A generation counter
    /// drops stale results when the user keeps typing; empty queries clear the
    /// match list synchronously without spawning a worker.
    fn run_workspace_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.query.trim().is_empty() {
            self.search.matches.clear();
            self.search.regex_error = None;
            self.search.is_searching = false;
            self.state.search = self.search.clone();
            cx.notify();
            return;
        }

        let params = self.search.params();
        let root = self.state.workspace.root.clone();
        self.search.is_searching = true;
        self.search_gen += 1;
        let gen = self.search_gen;
        self.state.search = self.search.clone();

        cx.spawn_in(window, async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    panels::search::SearchState::compute_search(&root, &params)
                })
                .await;
            let _ = this.update_in(cx, |app, _w, cx| {
                if app.search_gen != gen {
                    return;
                }
                app.search.apply_search_results(outcome);
                app.state.search = app.search.clone();
                cx.notify();
            });
        })
        .detach();
    }

    /// Async IntelliSense: fetch LSP + ext-host completions on a plain OS thread
    /// against a cloned language-service registry (the LSP round-trip blocks),
    /// then open the popup on the UI thread. A generation counter drops stale
    /// results from older keystrokes, and in-flight coalescing keeps at most one
    /// worker thread alive per burst (the newest request is re-issued on
    /// completion when more keystrokes arrived meanwhile).
    fn maybe_trigger_completions_async(
        &mut self,
        typed: Option<char>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (path, language, row, col, prefix) = {
            let Some(tab) = self.state.active_tab_mut() else {
                return;
            };
            if let Some(':') = typed {
                let line = tab.model.buffer.line(tab.cursor_row);
                let chars: Vec<char> = line.chars().collect();
                let prev = tab.cursor_col.checked_sub(1).and_then(|i| chars.get(i)).copied();
                let prev2 = tab.cursor_col.checked_sub(2).and_then(|i| chars.get(i)).copied();
                if prev != Some(':') || prev2 != Some(':') {
                    return;
                }
            }
            let word = tab.model.current_word_at_cursor();
            let pass = match typed {
                None => word.len() >= 2,
                Some('.') => !word.is_empty(),
                Some(':') => word.len() >= 2,
                Some(c) if c.is_alphanumeric() => word.len() >= 2,
                _ => false,
            };
            if !pass {
                return;
            }
            let prefix = match typed {
                Some('.') | Some(':') => String::new(),
                _ => word.clone(),
            };
            (
                std::path::PathBuf::from(&tab.path),
                tab.model.language.clone(),
                tab.cursor_row,
                tab.cursor_col,
                prefix,
            )
        };

        let registry = self.state.vsx.language_services.clone();
        self.completion_gen += 1;
        let gen = self.completion_gen;

        if self.completion_in_flight {
            self.completion_pending = true;
            return;
        }
        self.completion_in_flight = true;

        let apply_prefix = prefix.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let items = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                registry.get_completions(&language, &prefix, Some(path.as_path()), row, col)
            }))
            .unwrap_or_default();
            let _ = tx.send(items);
        });

        cx.spawn_in(window, async move |this, cx| {
            let items = rx.await.unwrap_or_default();
            let _ = this.update_in(cx, |app, _w, cx| {
                let stale = app.completion_gen != gen;
                app.completion_in_flight = false;
                let retry = app.completion_pending;
                app.completion_pending = false;
                if !stale && !items.is_empty() {
                    if let Some(tab) = app.state.active_tab_mut() {
                        if tab.cursor_row == row && tab.cursor_col == col {
                            tab.model
                                .completions
                                .open(items, apply_prefix.clone(), (row, col));
                        }
                    }
                }
                if retry {
                    app.maybe_trigger_completions_async(None, _w, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Ask the local completion model for ghost text once typing pauses.
    /// Debounced 350ms; any newer keystroke (ghost_gen bump) or cursor move
    /// makes the answer stale and it is dropped. Skipped while the IntelliSense
    /// popup is open, since both would claim Tab.
    fn schedule_ghost_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ghost_gen += 1;
        let gen = self.ghost_gen;
        let Some(tab) = self.state.active_tab() else {
            return;
        };
        if tab.model.completions.is_open || tab.model.language == "plaintext" {
            return;
        }
        let (row, col) = (tab.cursor_row, tab.cursor_col);
        let language = tab.model.language.clone();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(350))
                .await;
            let args = this
                .update_in(cx, |app, _w, _cx| {
                    if app.ghost_gen != gen {
                        return None;
                    }
                    let tab = app.state.active_tab()?;
                    if tab.cursor_row != row
                        || tab.cursor_col != col
                        || tab.model.completions.is_open
                    {
                        return None;
                    }
                    let sel = tab.model.cursors.primary;
                    if !sel.is_empty() {
                        return None;
                    }
                    let last = tab.lines.len().saturating_sub(1);
                    let prefix = crate::editor::engine::edit_proposal::text_in_range(
                        &tab.lines,
                        (0, 0),
                        (row, col),
                    );
                    let suffix = crate::editor::engine::edit_proposal::text_in_range(
                        &tab.lines,
                        (row, col),
                        (last, usize::MAX),
                    );
                    // Mid-line: only the rest of this line is worth predicting.
                    let single_line = !suffix.split('\n').next().unwrap_or("").trim().is_empty();
                    Some(::engine::domain::ai::inline_completion::InlineCompletionArgs {
                        prefix,
                        suffix,
                        language,
                        single_line,
                    })
                })
                .ok()
                .flatten();
            let Some(args) = args else { return };

            let (tx, rx) = tokio::sync::oneshot::channel();
            std::thread::spawn(move || {
                let text = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .ok()
                    .and_then(|rt| {
                        rt.block_on(::engine::domain::ai::inline_completion::ai_inline_completion(args)).ok()
                    })
                    .map(|c| c.text)
                    .unwrap_or_default();
                let _ = tx.send(text);
            });
            let Ok(text) = rx.await else { return };
            if text.is_empty() {
                return;
            }
            let _ = this.update_in(cx, |app, _w, cx| {
                if app.ghost_gen != gen {
                    return;
                }
                if let Some(tab) = app.state.active_tab_mut() {
                    if tab.cursor_row == row && tab.cursor_col == col && !tab.model.completions.is_open {
                        tab.model.ghost_text.set(text, row, col);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Cmd-K: send the instruction and the selection to the local edit model;
    /// the answer comes back as a diff awaiting accept (Enter) or reject (Esc).
    pub(crate) fn submit_inline_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ::engine::domain::editor::inline_edit::{edit_selection, InlineEditArgs};
        let st = &self.state.inline_edit;
        if st.prompt.trim().is_empty() || st.is_generating {
            return;
        }
        let (Some(range), Some(tab)) = (st.range, self.state.active_tab()) else {
            self.state.toast_manager.push_info("Open a file to use inline edit");
            return;
        };
        use crate::editor::engine::edit_proposal::text_in_range;
        let last = tab.lines.len().saturating_sub(1);
        let original = text_in_range(&tab.lines, range.0, range.1);
        let args = InlineEditArgs {
            instruction: st.prompt.clone(),
            selection: original.clone(),
            before: text_in_range(&tab.lines, (0, 0), range.0),
            after: text_in_range(&tab.lines, range.1, (last, usize::MAX)),
            language: tab.model.language.clone(),
            base_url: None,
            model: None,
        };
        self.state.inline_edit.is_generating = true;
        self.state.inline_edit.error = None;

        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let res = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt.block_on(edit_selection(args)),
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(res);
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(res) = rx.await else { return };
            let _ = this.update_in(cx, |app, _w, cx| {
                let st = &mut app.state.inline_edit;
                if !st.is_open {
                    return; // dismissed while the model was thinking
                }
                st.is_generating = false;
                match res {
                    Ok(proposed) => {
                        let p = crate::editor::engine::edit_proposal::EditProposal {
                            start: range.0,
                            end: range.1,
                            original,
                            proposed,
                        };
                        if p.is_noop() {
                            st.error = Some("The model proposed no change.".into());
                        } else {
                            st.diff = Some(p.diff(&st.target_file));
                            st.proposal = Some(p);
                        }
                    }
                    Err(e) => st.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Apply the held proposal as one undoable edit, unless the text moved on.
    pub(crate) fn accept_inline_edit(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.state.inline_edit.proposal.clone() else {
            return;
        };
        let applied = match self.state.active_tab_mut() {
            Some(tab) if !p.is_stale(&tab.lines) => {
                tab.model.apply_text_edits(&[p.to_text_edit()]);
                tab.sync_from_model();
                tab.dirty = true;
                true
            }
            _ => false,
        };
        if applied {
            self.state.inline_edit.close();
        } else {
            self.state.inline_edit.proposal = None;
            self.state.inline_edit.diff = None;
            self.state.inline_edit.error =
                Some("The text changed while the model was working; edit not applied.".into());
        }
        cx.notify();
    }

    pub fn open_file(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.state.open_file(path);
        if let Some(tab) = self.state.active_tab() {
            let content = tab.content();
            self.editor.update(cx, |ed, cx| {
                ed.set_value(content, window, cx);
            });
        }
    }

    pub fn open_workspace(
        &mut self,
        path: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.open_workspace(path);
        let content = self
            .state
            .active_tab()
            .map(|t| t.content().to_string())
            .unwrap_or_default();
        self.editor.update(cx, |ed, cx| {
            ed.set_value(&content, window, cx);
        });
        cx.notify();

        // Refresh git status off the UI thread so opening a large repo never
        // blocks the window on git subprocesses.
        crate::panels::scm::scm_run_async(self, window, cx, |_root| None);

        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(160))
                .await;
            let _ = this.update_in(cx, |this, _window, cx| {
                this.state.workspace.is_reloading = false;
                this.state.workspace.reloading_message = None;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn close_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.close_workspace();
        self.editor.update(cx, |ed, cx| {
            ed.set_value("", window, cx);
        });
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(160))
                .await;
            let _ = this.update_in(cx, |this, _window, cx| {
                this.state.workspace.is_reloading = false;
                this.state.workspace.reloading_message = None;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn reload_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.reload_workspace();
        let content = self
            .state
            .active_tab()
            .map(|t| t.content().to_string())
            .unwrap_or_default();
        self.editor.update(cx, |ed, cx| {
            ed.set_value(&content, window, cx);
        });
        cx.notify();

        // Refresh git status off the UI thread (see open_workspace).
        crate::panels::scm::scm_run_async(self, window, cx, |_root| None);

        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(160))
                .await;
            let _ = this.update_in(cx, |this, _window, cx| {
                this.state.workspace.is_reloading = false;
                this.state.workspace.reloading_message = None;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn prompt_open_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current_dir = if self.state.workspace.is_open && self.state.workspace.root.is_dir() {
            Some(self.state.workspace.root.clone())
        } else {
            dirs::home_dir()
        };
        cx.spawn_in(window, async move |this, cx| {
            let folder = cx
                .background_executor()
                .spawn(async move {
                    let mut picker = rfd::FileDialog::new().set_title("Open Workspace Folder");
                    if let Some(ref dir) = current_dir {
                        picker = picker.set_directory(dir);
                    }
                    picker.pick_folder()
                })
                .await;

            if let Some(folder) = folder {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.open_workspace(folder, window, cx);
                });
            }
        })
        .detach();
    }

    pub fn prompt_open_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current_dir = if self.state.workspace.is_open && self.state.workspace.root.is_dir() {
            Some(self.state.workspace.root.clone())
        } else {
            dirs::home_dir()
        };
        cx.spawn_in(window, async move |this, cx| {
            let file = cx
                .background_executor()
                .spawn(async move {
                    let mut picker = rfd::FileDialog::new().set_title("Open File");
                    if let Some(ref dir) = current_dir {
                        picker = picker.set_directory(dir);
                    }
                    picker.pick_file()
                })
                .await;

            if let Some(file) = file {
                let _ = this.update_in(cx, |this, window, cx| {
                    let p_str = file.to_string_lossy().to_string();
                    this.open_file(&p_str, window, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn prompt_save_file_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (content, current_dir, file_name) = if let Some(tab) = self.state.active_tab() {
            (
                tab.content().to_string(),
                std::path::Path::new(&tab.path).parent().map(|p| p.to_path_buf()),
                tab.title.clone(),
            )
        } else {
            return;
        };

        cx.spawn_in(window, async move |this, cx| {
            let save_path = cx
                .background_executor()
                .spawn(async move {
                    let mut picker = rfd::FileDialog::new()
                        .set_title("Save File As")
                        .set_file_name(&file_name);
                    if let Some(ref dir) = current_dir {
                        picker = picker.set_directory(dir);
                    }
                    picker.save_file()
                })
                .await;

            if let Some(save_path) = save_path {
                if std::fs::write(&save_path, &content).is_ok() {
                    let _ = this.update_in(cx, |this, window, cx| {
                        let p_str = save_path.to_string_lossy().to_string();
                        this.open_file(&p_str, window, cx);
                        this.state
                            .toast_manager
                            .push_info(&format!("Saved as: {}", save_path.display()));
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    pub fn goto_file_location(
        &mut self,
        path: &str,
        row: usize,
        col: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_file(path, window, cx);
        if let Some(tab) = self.state.active_tab_mut() {
            tab.cursor_row = row;
            tab.cursor_col = col;
            tab.model.set_cursor(row, col);
            tab.scroll_row = row.saturating_sub(10);
            self.state.status_message = format!("Jumped to {}:{}:{}", path, row + 1, col + 1);
        }
        self.state.layout.focused = crate::app_state::FocusedPanel::Editor;
        cx.notify();
    }

    pub fn select_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.state.select_tab(idx);
        if let Some(tab) = self.state.active_tab() {
            let content = tab.content();
            self.editor.update(cx, |ed, cx| {
                ed.set_value(content, window, cx);
            });
        }
    }

    pub fn close_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.state.close_tab(idx);
        if let Some(tab) = self.state.active_tab() {
            let content = tab.content();
            self.editor.update(cx, |ed, cx| {
                ed.set_value(content, window, cx);
            });
        } else {
            self.editor.update(cx, |ed, cx| {
                ed.set_value("", window, cx);
            });
        }
    }

    pub fn execute_input_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let trimmed = self.input_box.value.trim().to_string();
        if trimmed.is_empty() {
            self.input_box.close();
            return;
        }

        match self.input_box.mode {
            ui::InputBoxMode::NewFile => {
                let base = self
                    .input_box
                    .target_dir
                    .clone()
                    .unwrap_or_else(|| self.state.workspace_or_home());
                let resolved = base.join(&trimmed);

                if resolved.exists() {
                    self.input_box.error = Some("File or folder already exists".to_string());
                    return;
                }

                if let Some(parent) = resolved.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }

                if std::fs::write(&resolved, "").is_ok() {
                    self.state.refresh_file_tree();
                    let path_str = resolved.to_string_lossy().to_string();
                    self.open_file(&path_str, window, cx);
                    self.state
                        .toast_manager
                        .push_info(&format!("Created file: {trimmed}"));
                } else {
                    self.state
                        .toast_manager
                        .push_error(&format!("Failed to create file: {trimmed}"));
                }
                self.input_box.close();
            }
            ui::InputBoxMode::NewFolder => {
                let base = self
                    .input_box
                    .target_dir
                    .clone()
                    .unwrap_or_else(|| self.state.workspace_or_home());
                let resolved = base.join(&trimmed);

                if resolved.exists() {
                    self.input_box.error = Some("Folder already exists".to_string());
                    return;
                }

                if std::fs::create_dir_all(&resolved).is_ok() {
                    self.state.refresh_file_tree();
                    self.state
                        .toast_manager
                        .push_info(&format!("Created folder: {trimmed}"));
                } else {
                    self.state
                        .toast_manager
                        .push_error(&format!("Failed to create folder: {trimmed}"));
                }
                self.input_box.close();
            }
            ui::InputBoxMode::Rename => {
                if let Some(target) = self.input_box.target_path.clone() {
                    let parent = target.parent().unwrap_or(&self.state.workspace.root);
                    let new_path = parent.join(&trimmed);

                    if new_path != target && new_path.exists() {
                        self.input_box.error = Some("Target already exists".to_string());
                        return;
                    }

                    if std::fs::rename(&target, &new_path).is_ok() {
                        let old_str = target.to_string_lossy().to_string();
                        let new_str = new_path.to_string_lossy().to_string();

                        for tab in &mut self.state.editor.tabs {
                            if tab.path == old_str {
                                tab.path = new_str.clone();
                                tab.title = trimmed.to_string();
                            }
                        }
                        for tab in &mut self.state.editor.secondary_tabs {
                            if tab.path == old_str {
                                tab.path = new_str.clone();
                                tab.title = trimmed.to_string();
                            }
                        }
                        self.state.refresh_file_tree();
                        self.state.save_session();
                        self.state
                            .toast_manager
                            .push_info(&format!("Renamed to: {trimmed}"));
                    } else {
                        self.state
                            .toast_manager
                            .push_error(&format!("Failed to rename `{trimmed}`"));
                    }
                }
                self.input_box.close();
            }
            ui::InputBoxMode::Custom => {
                self.input_box.close();
            }
        }
    }

    pub fn select_secondary_tab(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.select_secondary_tab(idx);
        if let Some(tab) = self.state.active_tab() {
            let content = tab.content();
            self.editor.update(cx, |ed, cx| {
                ed.set_value(content, window, cx);
            });
        }
        cx.notify();
    }

    pub fn close_secondary_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.state.close_secondary_tab(idx);
        if let Some(tab) = self.state.active_tab() {
            let content = tab.content();
            self.editor.update(cx, |ed, cx| {
                ed.set_value(content, window, cx);
            });
        } else {
            self.editor.update(cx, |ed, cx| {
                ed.set_value("", window, cx);
            });
        }
        cx.notify();
    }

    /// Show a pending model edit in the diff viewer without touching the file.
    ///
    /// The baseline is what is really on disk rather than the proposal's own
    /// `old_content`, which can be stale if the file moved on since.
    pub fn open_proposal_diff(&mut self, idx: usize) {
        let Some(p) = self.state.chat.proposals.get(idx).cloned() else {
            return;
        };
        let path = self.state.resolve_workspace_path(&p.path);
        let base = std::fs::read_to_string(&path).unwrap_or(p.old_content);
        self.diff_viewer.open_buffer_diff(
            "On disk",
            &base,
            "Proposed",
            &p.new_content,
            &path.to_string_lossy(),
        );
    }

    pub fn save_active_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A preview tab holds text we extracted from a container (docx, xlsx,
        // pptx) or a placeholder for an image. Writing that buffer back would
        // replace the real file with its own summary, so saving is refused
        // rather than silently destroying the document.
        if let Some(tab) = self.state.active_tab() {
            if tab.preview.is_some() {
                let name = tab.title.clone();
                self.state
                    .toast_manager
                    .push_warning(&format!("{name} is a read-only preview — not saved"));
                return;
            }
        }

        // When format-on-save is enabled, run the LSP/toolchain formatter off the
        // UI thread (it can block up to ~2s on a slow server), apply the edits,
        // then write — so the saved file is formatted without freezing the editor.
        if self.state.settings.format_on_save {
            let Some((path, content, tab_size)) = self.state.active_tab().map(|t| {
                (
                    std::path::PathBuf::from(&t.path),
                    t.lines.join("\n"),
                    t.model.tab_size,
                )
            }) else {
                return;
            };
            let registry = self.state.vsx.language_services.clone();
            let (tx, rx) = tokio::sync::oneshot::channel();
            std::thread::spawn(move || {
                let edits = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    registry.format_document(&path, &content, tab_size, true)
                }))
                .ok()
                .flatten();
                let _ = tx.send(edits);
            });
            cx.spawn_in(window, async move |this, cx| {
                let edits = rx.await.ok().flatten();
                let _ = this.update_in(cx, |app, _w, cx| {
                    if let Some(edits) = edits {
                        if !edits.is_empty() {
                            if let Some(t) = app.state.active_tab_mut() {
                                t.model.apply_text_edits(&edits);
                                t.lines = t.model.buffer.lines().to_vec();
                                t.refresh_line_tokens();
                                t.dirty = true;
                            }
                        }
                    }
                    app.write_active_tab_to_disk(cx);
                });
            })
            .detach();
        } else {
            self.write_active_tab_to_disk(cx);
        }
    }

    /// Write the active tab to disk and surface a success/error toast.
    fn write_active_tab_to_disk(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.state.active_tab_mut() {
            let title = tab.title.clone();
            match tab.save_to_disk() {
                Ok(_) => {
                    self.state
                        .toast_manager
                        .push_success(&format!("Saved {}", title));
                }
                Err(e) => {
                    self.state
                        .toast_manager
                        .push_error(&format!("Failed to save {}: {}", title, e));
                }
            }
            cx.notify();
        }
    }

    pub fn save_current_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_active_file(window, cx);
    }

    /// Build (or build+run) the detected cross-platform mobile project for the
    /// selected platform/profile, streaming output live into the Build panel.
    /// The build runs on a worker thread so the UI never blocks.
    pub fn start_mobile_build(
        &mut self,
        run_on_device: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ::engine::domain::mobile::frameworks::{self, Platform, Profile};
        if self.state.devices.mobile_build.is_building {
            return;
        }
        if !self.state.workspace.is_open || self.state.devices.mobile_build.detected.is_none() {
            self.state.toast_manager.push_error(
                "No Flutter / React Native / KMP / Xamarin / Cordova project detected here",
            );
            cx.notify();
            return;
        }
        let root = self.state.workspace.root.clone();
        let platform = if self.state.devices.mobile_build.target_ios {
            Platform::Ios
        } else {
            Platform::Android
        };
        let profile = if self.state.devices.mobile_build.release {
            Profile::Release
        } else {
            Profile::Debug
        };

        self.state.devices.mobile_build.is_building = true;
        self.state.devices.mobile_build.output.clear();
        self.state.devices.mobile_build.last_status = None;
        cx.notify();

        // (is_done, text, is_stderr) — is_done carries the terminal status line.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(bool, String, bool)>();
        std::thread::spawn(move || {
            let tx_lines = tx.clone();
            let result = if run_on_device {
                frameworks::run(&root, platform, |line, is_err| {
                    let _ = tx_lines.send((false, line.to_string(), is_err));
                })
            } else {
                frameworks::build(&root, platform, profile, |line, is_err| {
                    let _ = tx_lines.send((false, line.to_string(), is_err));
                })
            };
            let status = match result {
                Ok(s) if s.success() => "✓ finished successfully".to_string(),
                Ok(s) => format!("✗ exited with code {}", s.code().unwrap_or(-1)),
                Err(e) => format!("✗ {e}"),
            };
            let _ = tx.send((true, status, false));
        });

        cx.spawn_in(window, async move |this, cx| {
            while let Some((is_done, text, is_err)) = rx.recv().await {
                let _ = this.update_in(cx, |app, _w, cx| {
                    if is_done {
                        app.state.devices.mobile_build.is_building = false;
                        app.state.devices.mobile_build.last_status = Some(text);
                    } else {
                        app.state.devices.mobile_build.push_line(text, is_err);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Build the detected iOS app on a GitHub Actions macOS runner (no Mac
    /// needed), streaming progress into the Build panel and downloading the
    /// resulting IPA to `dist/`. Runs on a dedicated thread with its own tokio
    /// runtime so the UI stays responsive.
    pub fn start_cloud_build(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ::engine::domain::mobile::{cloudbuild, credentials::SecretStore, frameworks};
        if self.state.devices.mobile_build.is_building {
            return;
        }
        let root = self.state.workspace.root.clone();
        let framework = match frameworks::detect(&root) {
            Some(p) => p.framework,
            None => {
                self.state
                    .toast_manager
                    .push_error("No mobile project detected in this folder");
                cx.notify();
                return;
            }
        };
        let slug = match cloudbuild::origin_url(&root)
            .ok()
            .and_then(|u| cloudbuild::parse_remote_url(&u))
        {
            Some(s) => s,
            None => {
                self.state
                    .toast_manager
                    .push_error("Cloud build needs a GitHub 'origin' remote");
                cx.notify();
                return;
            }
        };
        let token = SecretStore::default()
            .load_github_token()
            .ok()
            .flatten()
            .or_else(|| std::env::var("GITHUB_TOKEN").ok())
            .filter(|t| !t.is_empty());
        let token = match token {
            Some(t) => t,
            None => {
                self.state.toast_manager.push_error(
                    "No GitHub token — store one in credentials or set GITHUB_TOKEN",
                );
                cx.notify();
                return;
            }
        };

        self.state.devices.mobile_build.is_building = true;
        self.state.devices.mobile_build.output.clear();
        self.state.devices.mobile_build.last_status = None;
        self.state
            .devices.mobile_build
            .push_line("☁ Cloud build starting…".to_string(), false);
        cx.notify();

        // (is_done, text) — is_done carries the final status line.
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(bool, String)>();
        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = tx.send((true, format!("✗ runtime error: {e}")));
                    return;
                }
            };
            let tx_status = tx.clone();
            let result = rt.block_on(cloudbuild::run_cloud_build(
                &root,
                framework,
                slug,
                token,
                |line| {
                    let _ = tx_status.send((false, line));
                },
            ));
            let final_line = match result {
                Ok(path) => format!("✓ Done — IPA at {}", path.display()),
                Err(e) => format!("✗ {e}"),
            };
            let _ = tx.send((true, final_line));
        });

        cx.spawn_in(window, async move |this, cx| {
            while let Some((is_done, text)) = rx.recv().await {
                let _ = this.update_in(cx, |app, _w, cx| {
                    if is_done {
                        app.state.devices.mobile_build.is_building = false;
                        app.state.devices.mobile_build.last_status = Some(text);
                    } else {
                        app.state.devices.mobile_build.push_line(text, false);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Start or stop the Metro/Expo dev server for the detected project.
    pub fn toggle_mobile_dev_server(&mut self, cx: &mut Context<Self>) {
        use ::engine::domain::mobile::frameworks;
        if let Some(mut ds) = self.mobile_dev_server.take() {
            let _ = ds.stop();
            self.state.devices.mobile_build.dev_server_running = false;
            self.state
                .devices.mobile_build
                .push_line("[dev server stopped]".to_string(), false);
            cx.notify();
            return;
        }
        let root = self.state.workspace.root.clone();
        match frameworks::start_dev_server(&root) {
            Ok(Some(ds)) => {
                self.state
                    .devices.mobile_build
                    .push_line(format!("[dev server] {}", ds.label()), false);
                self.state.devices.mobile_build.dev_server_running = true;
                self.mobile_dev_server = Some(ds);
            }
            Ok(None) => self.state.toast_manager.push_info(
                "This framework has no separate dev server (Flutter hot reload runs inside `flutter run`)",
            ),
            Err(e) => self.state.toast_manager.push_error(&format!("{e}")),
        }
        cx.notify();
    }

    /// Drain dev-server output into the Build panel and drop the handle if the
    /// server exited. Returns whether anything changed (for the tick loop to
    /// decide if a re-render is needed). Called from the tick loop.
    fn poll_mobile_dev_server(&mut self) -> bool {
        let lines = match &self.mobile_dev_server {
            Some(ds) => ds.poll_lines(),
            None => return false,
        };
        let mut changed = !lines.is_empty();
        for (line, is_err) in lines {
            self.state.devices.mobile_build.push_line(line, is_err);
        }
        let exited = self
            .mobile_dev_server
            .as_mut()
            .map(|ds| !ds.is_running())
            .unwrap_or(false);
        if exited {
            self.mobile_dev_server = None;
            self.state.devices.mobile_build.dev_server_running = false;
            self.state
                .devices.mobile_build
                .push_line("[dev server exited]".to_string(), false);
            changed = true;
        }
        changed
    }

    /// Format the active tab via LSP/toolchain off the UI thread, then apply the
    /// edits. Used by the explicit "Format Document" command and shortcut.
    pub fn format_active_tab_async(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, content, tab_size)) = self.state.active_tab().map(|t| {
            (
                std::path::PathBuf::from(&t.path),
                t.lines.join("\n"),
                t.model.tab_size,
            )
        }) else {
            return;
        };
        let registry = self.state.vsx.language_services.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let edits = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                registry.format_document(&path, &content, tab_size, true)
            }))
            .ok()
            .flatten();
            let _ = tx.send(edits);
        });
        cx.spawn_in(window, async move |this, cx| {
            let edits = rx.await.ok().flatten();
            let _ = this.update_in(cx, |app, _w, cx| {
                if let Some(edits) = edits {
                    if !edits.is_empty() {
                        if let Some(t) = app.state.active_tab_mut() {
                            t.model.apply_text_edits(&edits);
                            t.lines = t.model.buffer.lines().to_vec();
                            t.refresh_line_tokens();
                            t.dirty = true;
                            let title = t.title.clone();
                            app.state.status_message = format!("Formatted {title}");
                            cx.notify();
                        }
                    }
                }
            });
        })
        .detach();
    }

    /// Find references for the symbol at the cursor off the UI thread, then open
    /// the references panel with the results.
    pub fn find_references_async(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((lines, path, word, row, col)) = self.state.references_query_for_active_tab()
        else {
            return;
        };
        if word.is_empty() {
            self.state.status_message = "No symbol at cursor for references".to_string();
            cx.notify();
            return;
        }
        let registry = self.state.vsx.language_services.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let refs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                registry.find_references(&lines, &path, row, col)
            }))
            .unwrap_or_default();
            let _ = tx.send(refs);
        });
        cx.spawn_in(window, async move |this, cx| {
            let refs = rx.await.unwrap_or_default();
            let _ = this.update_in(cx, |app, _w, cx| {
                if !refs.is_empty() {
                    let count = refs.len();
                    app.state.lang.references.open(word.clone(), refs, row, col);
                    app.state.status_message =
                        format!("Found {} reference(s) for '{}'", count, word);
                } else {
                    app.state.status_message = format!("No references found for '{}'", word);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Auto-save (afterDelay): save the active tab ~1s after it first became
    /// dirty. Quiet by design — the status bar reports it, no toast, and no
    /// format-on-save (formatting stays tied to explicit saves so a burst of
    /// typing never rewrites the file under the caret every second).
    fn poll_auto_save(&mut self, cx: &mut Context<Self>) {
        let mode = self.state.settings.auto_save;
        let dirty = self.state.active_tab().map(|t| t.dirty).unwrap_or(false);
        if mode != crate::app_state::AutoSaveMode::AfterDelay || !dirty {
            self.state.settings.auto_save_dirty_since_ms = None;
            return;
        }
        let now = chrono::Local::now().timestamp_millis() as u64;
        match self.state.settings.auto_save_dirty_since_ms {
            None => self.state.settings.auto_save_dirty_since_ms = Some(now),
            Some(since) => {
                if now.saturating_sub(since) >= 1000 {
                    self.state.settings.auto_save_dirty_since_ms = None;
                    if let Some(tab) = self.state.active_tab_mut() {
                        let title = tab.title.clone();
                        if tab.save_to_disk().is_ok() {
                            self.state.status_message = format!("Auto-saved {title}");
                        }
                    }
                    cx.notify();
                }
            }
        }
    }

    pub fn execute_terminal_command(&mut self, cmd: &str) {
        self.state.execute_terminal_command(cmd);
    }
}

impl Render for HadesAppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Poll live background PTY stdout, AI streaming turns and logcat
        self.state.sync_terminal_lines();
        self.state.poll_ai_turn();
        self.state.logcat.sync();
        // Garbage-collect expired toast notifications
        self.state.toast_manager.gc();

        let root = div()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
                    if !this.focus_handle.is_focused(window) {
                        window.focus(&this.focus_handle, cx);
                    }
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key_event(event, window, cx);
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                let mut changed = false;
                let pos_x: f32 = event.position.x.into();
                let pos_y: f32 = event.position.y.into();
                let window_w: f32 = window.viewport_size().width.into();
                let window_h: f32 = window.viewport_size().height.into();

                if this.state.layout.resizing_sidebar {
                    // Activity bar width is 48.0
                    let new_w = (pos_x - 48.0).clamp(160.0, 700.0);
                    if (this.state.layout.sidebar_width - new_w).abs() > 0.5 {
                        this.state.layout.sidebar_width = new_w;
                        changed = true;
                    }
                }
                if this.state.layout.resizing_right {
                    let preview_extra = if this.state.layout.iphone_open {
                        this.state.layout.iphone_width + 5.0
                    } else {
                        0.0
                    };
                    let new_w = (window_w - pos_x - preview_extra).clamp(240.0, 800.0);
                    if (this.state.layout.right_sidebar_width - new_w).abs() > 0.5 {
                        this.state.layout.right_sidebar_width = new_w;
                        changed = true;
                    }
                }
                if this.state.layout.resizing_iphone {
                    let new_w = (window_w - pos_x).clamp(280.0, 700.0);
                    if (this.state.layout.iphone_width - new_w).abs() > 0.5 {
                        this.state.layout.iphone_width = new_w;
                        changed = true;
                    }
                }
                if this.state.layout.resizing_bottom {
                    // Status bar is 24.0 at the bottom
                    let new_h =
                        (window_h - 24.0 - pos_y).clamp(100.0, (window_h * 0.75).max(300.0));
                    if (this.state.layout.bottom_height - new_h).abs() > 0.5 {
                        this.state.layout.bottom_height = new_h;
                        changed = true;
                    }
                }
                if this.state.markdown_preview.is_resizing {
                    let editor_start_x = 48.0
                        + if this.state.layout.left_open {
                            this.state.layout.sidebar_width
                        } else {
                            0.0
                        };
                    let editor_end_x = window_w
                        - (if this.state.layout.right_open {
                            this.state.layout.right_sidebar_width
                        } else {
                            0.0
                        })
                        - (if this.state.layout.iphone_open {
                            this.state.layout.iphone_width
                        } else {
                            0.0
                        });
                    let editor_w = (editor_end_x - editor_start_x).max(200.0);
                    let preview_w = (editor_end_x - pos_x).clamp(160.0, editor_w - 160.0);
                    let new_pct = (preview_w / editor_w) * 100.0;
                    if (this.state.markdown_preview.width_pct - new_pct).abs() > 0.5 {
                        this.state.markdown_preview.width_pct = new_pct.clamp(20.0, 75.0);
                        changed = true;
                    }
                }
                if changed {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, _window, cx| {
                    if this.state.layout.resizing_sidebar
                        || this.state.layout.resizing_right
                        || this.state.layout.resizing_iphone
                        || this.state.layout.resizing_bottom
                        || this.state.markdown_preview.is_resizing
                    {
                        this.state.layout.resizing_sidebar = false;
                        this.state.layout.resizing_right = false;
                        this.state.layout.resizing_iphone = false;
                        this.state.layout.resizing_bottom = false;
                        this.state.markdown_preview.is_resizing = false;
                        cx.notify();
                    }
                }),
            )
            .child(ui::render_workspace(
                &self.state,
                &self.editor,
                &self.search,
                &self.state.scm,
                &self.diff_viewer,
                &self.quick_open,
                &self.input_box,
                &self.registry,
                cx,
            ));
        // After the tree is built, so every `live_frame::painted` call is in.
        self.frames.sweep(window);
        root
    }
}

impl HadesAppView {
    fn handle_key_event(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
        let shift = event.keystroke.modifiers.shift;
        let alt = event.keystroke.modifiers.alt;

        // A panel text field may own the keyboard (filters, URL bar).
        if self.state.handle_text_capture(key, ctrl, shift, alt) {
            cx.notify();
            return;
        }

        // F1: Universal Command Palette (VS Code / Cursor parity)
        if key == "f1" {
            self.quick_open.open_commands(&self.state, &self.commands);
            cx.notify();
            return;
        }

        // Shift+F5: Stop Debugging
        if key == "f5" && shift && !alt
            && self.state.debug.is_debugging() {
                self.state.debug.stop_session();
                self.state
                    .toast_manager
                    .push_warning("Debugger: Session Stopped (Shift+F5)");
                cx.notify();
                return;
            }

        // F5: Start Debugging / Continue
        if key == "f5" && !alt && !shift {
            self.state.set_activity(app_state::ActivityTab::Debug);
            self.state.layout.left_open = true;
            if self.state.debug.is_debugging() {
                if self.state.debug.adapter_attached {
                    self.state.debug.session_status = crate::panels::debug::DebugSessionStatus::Running;
                    self.state.debug.debug_output.push("[DAP] Continued execution (F5).".to_string());
                    self.state
                        .toast_manager
                        .push_info("Debugger: Continue (F5)");
                } else {
                    self.state.debug.debug_output.push(
                        "[DAP] Continue ignored — no adapter attached.".to_string(),
                    );
                    self.state
                        .toast_manager
                        .push_warning("Debugger: no adapter attached");
                }
            } else {
                let cfg = self.state.run_configs.selected_launch_config().cloned();
                let (name, prog) = if let Some(c) = cfg {
                    (c.name, c.program.unwrap_or_default())
                } else {
                    ("Default Debug Target".to_string(), "src-native/src/main.rs".to_string())
                };
                self.state.debug.start_session(&name, &prog);
                self.state.run_configs.last_status = Some((
                    name.clone(),
                    false,
                    "No debug adapter attached; nothing is running.".to_string(),
                ));
                self.state
                    .toast_manager
                    .push_info(&format!("Debug session requested: {} (no adapter attached)", name));
            }
            cx.notify();
            return;
        }

        // F9: Toggle Breakpoint on active line
        if key == "f9" {
            if let Some(tab) = self.state.active_tab() {
                let file = tab.path.clone();
                let line = tab.cursor_row + 1;
                let added = self.state.debug.toggle_breakpoint(&file, line);
                let short_file = file.split(['/', '\\']).next_back().unwrap_or(&file);
                let msg = if added {
                    format!("Breakpoint added at {}:{}", short_file, line)
                } else {
                    format!("Breakpoint removed at {}:{}", short_file, line)
                };
                self.state.toast_manager.push_info(&msg);
                cx.notify();
                return;
            }
        }

        // F10: Step Over
        if key == "f10"
            && self.state.debug.is_debugging() {
                if self.state.debug.adapter_attached {
                    self.state.debug.debug_output.push("[DAP] Stepped over line (F10).".to_string());
                    self.state.toast_manager.push_info("Debugger: Step Over (F10)");
                } else {
                    self.state.debug.debug_output.push(
                        "[DAP] Step over ignored — no adapter attached.".to_string(),
                    );
                    self.state.toast_manager.push_warning("Debugger: no adapter attached");
                }
                cx.notify();
                return;
            }

        // F11: Step Into (when not shift)
        if key == "f11" && !shift
            && self.state.debug.is_debugging() {
                if self.state.debug.adapter_attached {
                    self.state.debug.debug_output.push("[DAP] Stepped into frame (F11).".to_string());
                    self.state.toast_manager.push_info("Debugger: Step Into (F11)");
                } else {
                    self.state.debug.debug_output.push(
                        "[DAP] Step into ignored — no adapter attached.".to_string(),
                    );
                    self.state.toast_manager.push_warning("Debugger: no adapter attached");
                }
                cx.notify();
                return;
            }

        // Alt+Z: Toggle Word Wrap
        if alt && key == "z" {
            if let Some(tab) = self.state.active_tab_mut() {
                let enabled = tab.model.toggle_word_wrap();
                let msg = if enabled {
                    "Word Wrap: On (100 cols)"
                } else {
                    "Word Wrap: Off"
                };
                self.state.toast_manager.push_info(msg);
                cx.notify();
                return;
            }
        }

        // Monaco Diff Viewer Hunk Navigation: Alt+F5 (Next Hunk), Shift+Alt+F5 (Prev Hunk)
        if self.diff_viewer.is_open && alt && key == "f5" {
            if shift {
                self.diff_viewer.prev_hunk();
            } else {
                self.diff_viewer.next_hunk();
            }
            cx.notify();
            return;
        }

        // Diff Viewer escape handling
        if self.diff_viewer.is_open && key == "escape" {
            self.diff_viewer.close();
            cx.notify();
            return;
        }

        // Context menu escape handling
        if self.state.context_menu.is_open && key == "escape" {
            self.state.context_menu.close();
            cx.notify();
            return;
        }

        // Rename Symbol modal handling when open
        if self.state.lang.rename.is_open {
            match key {
                "escape" => {
                    self.state.lang.rename.close();
                    cx.notify();
                    return;
                }
                "enter" => {
                    self.state.commit_rename();
                    cx.notify();
                    return;
                }
                "backspace" => {
                    self.state.lang.rename.backspace();
                    cx.notify();
                    return;
                }
                c if c.chars().count() == 1 && !ctrl && !alt => {
                    if let Some(ch) = c.chars().next() {
                        self.state.lang.rename.insert_char(ch);
                        cx.notify();
                    }
                    return;
                }
                _ => return,
            }
        }

        // Code Action menu handling when open
        if self.state.lang.code_actions.is_open {
            match key {
                "escape" => {
                    self.state.lang.code_actions.close();
                    cx.notify();
                    return;
                }
                "up" => {
                    self.state.lang.code_actions.select_prev();
                    cx.notify();
                    return;
                }
                "down" => {
                    self.state.lang.code_actions.select_next();
                    cx.notify();
                    return;
                }
                "enter" => {
                    self.state.apply_selected_code_action();
                    cx.notify();
                    return;
                }
                _ => return,
            }
        }

        // References Peek overlay handling when open
        if self.state.lang.references.is_open {
            match key {
                "escape" => {
                    self.state.lang.references.close();
                    cx.notify();
                    return;
                }
                "up" => {
                    self.state.lang.references.select_prev();
                    cx.notify();
                    return;
                }
                "down" => {
                    self.state.lang.references.select_next();
                    cx.notify();
                    return;
                }
                "enter" => {
                    if let Some(loc) = self.state.lang.references.selected_reference().cloned() {
                        let path = loc.file_path.to_string_lossy().to_string();
                        let row = loc.row;
                        let col = loc.col;
                        self.open_file(&path, window, cx);
                        if let Some(tab) = self.state.active_tab_mut() {
                            tab.cursor_row = row;
                            tab.cursor_col = col;
                            tab.scroll_row = row.saturating_sub(5);
                        }
                        self.state.lang.references.close();
                        cx.notify();
                    }
                    return;
                }
                _ => return,
            }
        }

        // Inline Edit overlay handling when open
        if self.state.inline_edit.is_open {
            match key {
                "escape" => {
                    self.state.inline_edit.close();
                    cx.notify();
                    return;
                }
                "enter" => {
                    if self.state.inline_edit.proposal.is_some() {
                        self.accept_inline_edit(cx);
                    } else {
                        self.submit_inline_edit(window, cx);
                    }
                    return;
                }
                "backspace" => {
                    self.state.inline_edit.prompt.pop();
                    cx.notify();
                    return;
                }
                c if c.chars().count() == 1 && !ctrl => {
                    self.state.inline_edit.prompt.push_str(c);
                    cx.notify();
                    return;
                }
                _ => return,
            }
        }

        // VS Code-Style Inline File/Folder Creation in Explorer
        if let Some(mut create) = self.state.workspace.explorer_create.clone() {
            match key {
                "escape" => {
                    self.state.workspace.explorer_create = None;
                    cx.notify();
                    return;
                }
                "enter" => {
                    let trimmed = create.name.trim().to_string();
                    if !trimmed.is_empty() {
                        let base = create
                            .parent_dir
                            .clone()
                            .unwrap_or_else(|| self.state.workspace_or_home());
                        let target = base.join(&trimmed);
                        if create.is_dir {
                            if let Err(e) = std::fs::create_dir_all(&target) {
                                self.state.toast_manager.push_error(&format!("Failed to create folder: {e}"));
                            } else {
                                self.state.refresh_file_tree();
                                if let Some(ref p) = create.parent_dir {
                                    crate::state::file_tree::FileNode::expand_path(&mut self.state.workspace.tree, p);
                                }
                                self.state.toast_manager.push_success(&format!("Created folder: {trimmed}"));
                            }
                        } else {
                            if let Some(parent) = target.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            if let Err(e) = std::fs::write(&target, "") {
                                self.state.toast_manager.push_error(&format!("Failed to create file: {e}"));
                            } else {
                                self.state.refresh_file_tree();
                                if let Some(ref p) = create.parent_dir {
                                    crate::state::file_tree::FileNode::expand_path(&mut self.state.workspace.tree, p);
                                }
                                let target_str = target.to_string_lossy().to_string();
                                self.open_file(&target_str, window, cx);
                                self.state.layout.focused = app_state::FocusedPanel::Editor;
                                self.state.toast_manager.push_success(&format!("Created file: {trimmed}"));
                            }
                        }
                    }
                    self.state.workspace.explorer_create = None;
                    cx.notify();
                    return;
                }
                "backspace" => {
                    create.name.pop();
                    self.state.workspace.explorer_create = Some(create);
                    cx.notify();
                    return;
                }
                "space" => {
                    create.name.push(' ');
                    self.state.workspace.explorer_create = Some(create);
                    cx.notify();
                    return;
                }
                "v" if ctrl => {
                    if let Some(item) = cx.read_from_clipboard() {
                        if let Some(text) = item.text() {
                            let single = text.lines().next().unwrap_or("").trim();
                            create.name.push_str(single);
                            self.state.workspace.explorer_create = Some(create);
                            cx.notify();
                        }
                    }
                    return;
                }
                c if c.chars().count() == 1 && !ctrl && !alt => {
                    create.name.push_str(c);
                    self.state.workspace.explorer_create = Some(create);
                    cx.notify();
                    return;
                }
                _ => return,
            }
        }

        // Interactive Input Box handling when open
        if self.input_box.is_open {
            match key {
                "escape" => {
                    self.input_box.close();
                    cx.notify();
                    return;
                }
                "enter" => {
                    self.execute_input_box(window, cx);
                    cx.notify();
                    return;
                }
                "backspace" => {
                    self.input_box.value.pop();
                    self.input_box.validate();
                    cx.notify();
                    return;
                }
                "space" => {
                    self.input_box.value.push(' ');
                    self.input_box.validate();
                    cx.notify();
                    return;
                }
                "v" if ctrl => {
                    if let Some(item) = cx.read_from_clipboard() {
                        if let Some(text) = item.text() {
                            let single = text.lines().next().unwrap_or("").trim();
                            self.input_box.value.push_str(single);
                            self.input_box.validate();
                            cx.notify();
                        }
                    }
                    return;
                }
                c if c.chars().count() == 1 && !ctrl && !alt => {
                    self.input_box.value.push_str(c);
                    self.input_box.validate();
                    cx.notify();
                    return;
                }
                _ => return,
            }
        }

        // Quick Open Modal handling when open
        if self.quick_open.is_open {
            match key {
                "escape" => {
                    self.quick_open.close();
                    cx.notify();
                    return;
                }
                "up" => {
                    if self.quick_open.selected_idx > 0 {
                        self.quick_open.selected_idx -= 1;
                        cx.notify();
                    }
                    return;
                }
                "down" => {
                    let max_len = if self.quick_open.is_command_mode() {
                        self.quick_open.filtered_commands.len()
                    } else if self.quick_open.is_symbol_mode() {
                        self.quick_open.filtered_symbols.len()
                    } else if self.quick_open.is_workspace_symbol_mode() {
                        self.quick_open.filtered_workspace_symbols.len()
                    } else {
                        self.quick_open.filtered_files.len()
                    };
                    if max_len > 0 && self.quick_open.selected_idx + 1 < max_len {
                        self.quick_open.selected_idx += 1;
                        cx.notify();
                    }
                    return;
                }
                "enter" => {
                    if self.quick_open.is_command_mode() {
                        if let Some(cmd) = self
                            .quick_open
                            .filtered_commands
                            .get(self.quick_open.selected_idx)
                        {
                            let cmd_id = cmd.id;
                            self.quick_open.close();
                            ui::quick_open::execute_command(self, cmd_id, window, cx);
                            cx.notify();
                            return;
                        }
                    } else if self.quick_open.is_symbol_mode() {
                        if let Some(sym) = self
                            .quick_open
                            .filtered_symbols
                            .get(self.quick_open.selected_idx)
                        {
                            let line_num = sym.range.start.line;
                            if let Some(tab) = self.state.active_tab_mut() {
                                tab.cursor_row = line_num;
                                tab.cursor_col = 0;
                                tab.scroll_row = line_num.saturating_sub(5);
                            }
                            self.quick_open.close();
                            cx.notify();
                            return;
                        }
                    } else if self.quick_open.is_workspace_symbol_mode() {
                        if let Some(sym) = self
                            .quick_open
                            .filtered_workspace_symbols
                            .get(self.quick_open.selected_idx)
                            .cloned()
                        {
                            let line_num = sym.line;
                            let file_path = sym.file_path.clone();
                            self.open_file(&file_path, window, cx);
                            if let Some(tab) = self.state.active_tab_mut() {
                                tab.cursor_row = line_num;
                                tab.cursor_col = 0;
                                tab.scroll_row = line_num.saturating_sub(5);
                            }
                            self.quick_open.close();
                            cx.notify();
                            return;
                        }
                    } else if self.quick_open.is_line_mode() {
                        let line_query = self.quick_open.query.trim_start_matches(':').trim();
                        let parts: Vec<&str> = line_query.split(':').collect();
                        if let Some(target_line) =
                            parts.first().and_then(|s| s.parse::<usize>().ok())
                        {
                            let target_col = parts
                                .get(1)
                                .and_then(|s| s.parse::<usize>().ok())
                                .unwrap_or(1);
                            if let Some(tab) = self.state.active_tab_mut() {
                                let max_line = tab.lines.len().max(1);
                                let row = target_line.clamp(1, max_line).saturating_sub(1);
                                let col = target_col.saturating_sub(1);
                                tab.cursor_row = row;
                                tab.cursor_col = col;
                                tab.model.set_cursor(row, col);
                                tab.scroll_row = row.saturating_sub(10);
                                self.state.status_message =
                                    format!("Jumped to line {}, column {}", row + 1, col + 1);
                            }
                        }
                        self.quick_open.close();
                        cx.notify();
                        return;
                    } else if let Some(path) = self
                        .quick_open
                        .filtered_files
                        .get(self.quick_open.selected_idx)
                        .cloned()
                    {
                        self.open_file(&path, window, cx);
                        self.quick_open.close();
                        cx.notify();
                        return;
                    }
                    return;
                }
                "backspace" => {
                    self.quick_open.query.pop();
                    self.quick_open.refresh_list(&self.state, &self.commands);
                    cx.notify();
                    return;
                }
                c if c.chars().count() == 1 && !ctrl => {
                    self.quick_open.query.push_str(c);
                    self.quick_open.refresh_list(&self.state, &self.commands);
                    cx.notify();
                    return;
                }
                _ => return,
            }
        }

        // Multi-Cursor Column Selection / Caret Above & Below: Ctrl+Alt+Up / Ctrl+Alt+Down
        if ctrl && alt {
            match key {
                "up" => {
                    self.state.add_cursor_above();
                    cx.notify();
                    return;
                }
                "down" => {
                    self.state.add_cursor_below();
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // Global shortcuts
        if ctrl {
            match key {
                "=" | "+" => {
                    self.state.settings.font_size = (self.state.settings.font_size + 1).min(36);
                    self.state
                        .toast_manager
                        .push_info(&format!("Zoom In (Font: {}px)", self.state.settings.font_size));
                    cx.notify();
                    return;
                }
                "-" | "_" => {
                    self.state.settings.font_size = (self.state.settings.font_size.saturating_sub(1)).max(9);
                    self.state
                        .toast_manager
                        .push_info(&format!("Zoom Out (Font: {}px)", self.state.settings.font_size));
                    cx.notify();
                    return;
                }
                "0" => {
                    self.state.settings.font_size = 14;
                    self.state
                        .toast_manager
                        .push_info("Reset Zoom (Font: 14px)");
                    cx.notify();
                    return;
                }
                "b" if shift => {
                    self.state.set_activity(app_state::ActivityTab::Debug);
                    self.state.layout.left_open = true;
                    if let Some(task) = self.state.run_configs.tasks.first().cloned() {
                        let ctx = crate::panels::run_configs::VarContext {
                            workspace_folder: Some(
                                self.state.workspace.root.to_string_lossy().to_string(),
                            ),
                            file: self.state.active_tab().map(|t| t.path.clone()),
                            line_number: self.state.active_tab().map(|t| t.cursor_row + 1),
                            selected_text: None,
                            exec_path: std::env::current_exe()
                                .ok()
                                .map(|p| p.to_string_lossy().to_string()),
                        };
                        let cmd = crate::panels::run_configs::build_task_command(&task, &ctx);
                        self.execute_terminal_command(&cmd);
                        self.state.layout.bottom_open = true;
                        self.state
                            .toast_manager
                            .push_info(&format!("Running task: {}", task.label));
                    } else {
                        self.state
                            .toast_manager
                            .push_info("Open Run & Debug to configure tasks");
                    }
                    cx.notify();
                    return;
                }
                "m" if shift => {
                    self.state
                        .set_bottom_tab(crate::domain::layout::BottomPanelTab::Problems);
                    self.state.layout.bottom_open = true;
                    cx.notify();
                    return;
                }
                "u" if shift => {
                    self.state.layout.activity =
                        crate::domain::layout::ActivityTab::ExternalBrowser;
                    self.state.layout.left_open = true;
                    cx.notify();
                    return;
                }
                "y" if shift => {
                    self.state
                        .set_bottom_tab(crate::domain::layout::BottomPanelTab::DebugConsole);
                    self.state.layout.bottom_open = true;
                    cx.notify();
                    return;
                }
                "," => {
                    self.state.set_activity(app_state::ActivityTab::Settings);
                    self.state.layout.left_open = true;
                    cx.notify();
                    return;
                }
                "i" => {
                    self.state.layout.focused = app_state::FocusedPanel::Composer;
                    self.state.layout.right_open = true;
                    cx.notify();
                    return;
                }
                "p" if shift => {
                    self.quick_open.open_commands(&self.state, &self.commands);
                    cx.notify();
                    return;
                }
                "p" => {
                    self.quick_open.open(&self.state, &self.commands);
                    cx.notify();
                    return;
                }
                "o" if shift => {
                    self.quick_open.open_symbols(&self.state, &self.commands);
                    cx.notify();
                    return;
                }
                "e" if shift => {
                    self.state.set_activity(app_state::ActivityTab::Explorer);
                    cx.notify();
                    return;
                }
                "f" if shift => {
                    self.state.set_activity(app_state::ActivityTab::Search);
                    self.search.focused_field = panels::search::SearchFocusedField::Query;
                    self.state.search = self.search.clone();
                    cx.notify();
                    return;
                }
                "f" => {
                    self.state.toggle_find_bar();
                    cx.notify();
                    return;
                }
                "g" if shift => {
                    self.state
                        .set_activity(app_state::ActivityTab::SourceControl);
                    cx.notify();
                    return;
                }
                "g" if !shift => {
                    let cmds = self.commands.clone();
                    self.quick_open.open_line(&self.state, &cmds);
                    cx.notify();
                    return;
                }
                "d" if shift => {
                    self.state.set_activity(app_state::ActivityTab::Debug);
                    cx.notify();
                    return;
                }
                "x" if shift => {
                    self.state.set_activity(app_state::ActivityTab::Extensions);
                    cx.notify();
                    return;
                }
                "v" if shift => {
                    self.state.toggle_markdown_preview();
                    cx.notify();
                    return;
                }
                "w" => {
                    if self.state.editor.is_split && self.state.editor.active_pane == 1 {
                        if let Some(idx) = self.state.editor.active_secondary_idx {
                            self.close_secondary_tab(idx, window, cx);
                            return;
                        }
                    }
                    if let Some(idx) = self.state.editor.active_idx {
                        self.close_tab(idx, window, cx);
                    }
                    cx.notify();
                    return;
                }
                "\\" => {
                    self.state.split_editor();
                    cx.notify();
                    return;
                }
                "1" => {
                    self.state.focus_pane(0);
                    cx.notify();
                    return;
                }
                "2" => {
                    if self.state.editor.is_split {
                        self.state.focus_pane(1);
                        cx.notify();
                        return;
                    }
                }
                "n" => {
                    self.state.set_activity(app_state::ActivityTab::Explorer);
                    self.state.layout.left_open = true;
                    self.state.workspace.explorer_create = Some(crate::app_state::ExplorerCreateState {
                        is_dir: false,
                        name: String::new(),
                        parent_dir: None,
                    });
                    self.state.layout.focused = app_state::FocusedPanel::Explorer;
                    window.focus(&self.focus_handle, cx);
                    cx.notify();
                    return;
                }
                "t" => {
                    self.quick_open
                        .open_workspace_symbols(&self.state, &self.commands);
                    cx.notify();
                    return;
                }
                "o" => {
                    if shift {
                        self.prompt_open_folder(window, cx);
                    } else {
                        self.prompt_open_file(window, cx);
                    }
                    cx.notify();
                    return;
                }
                "`" | "~" => {
                    self.state.toggle_bottom_panel();
                    cx.notify();
                    return;
                }
                "b" => {
                    self.state.toggle_left_sidebar();
                    cx.notify();
                    return;
                }
                "j" => {
                    self.state.toggle_bottom_panel();
                    cx.notify();
                    return;
                }
                "l" if !shift => {
                    self.state.layout.focused = app_state::FocusedPanel::Composer;
                    self.state.layout.right_open = true;
                    cx.notify();
                    return;
                }
                "s" => {
                    self.save_current_file(window, cx);
                    cx.notify();
                    return;
                }
                "k" => {
                    let active_file = self
                        .state
                        .active_tab()
                        .map(|t| t.path.clone())
                        .unwrap_or_default();
                    let line = self
                        .state
                        .active_tab()
                        .map(|t| t.cursor_row + 1)
                        .unwrap_or(1);
                    // Edit the selection, or the current line when nothing is selected.
                    let (range, selected) = match self.state.active_tab() {
                        Some(t) => {
                            let sel = t.model.cursors.primary;
                            let (s, e) = (sel.start(), sel.end());
                            let range = if sel.is_empty() {
                                let len = t.current_line().chars().count();
                                ((t.cursor_row, 0), (t.cursor_row, len))
                            } else {
                                ((s.row, s.col), (e.row, e.col))
                            };
                            let text = crate::editor::engine::edit_proposal::text_in_range(
                                &t.lines, range.0, range.1,
                            );
                            (Some(range), text)
                        }
                        None => (None, String::new()),
                    };
                    self.state
                        .inline_edit
                        .open(100.0, 180.0, active_file, line, selected);
                    self.state.inline_edit.range = range;
                    cx.notify();
                    return;
                }
                "z" if !shift => {
                    if let Some(tab) = self.state.active_tab_mut() {
                        tab.undo();
                        cx.notify();
                    }
                    return;
                }
                "y" | "z" if shift => {
                    if let Some(tab) = self.state.active_tab_mut() {
                        tab.redo();
                        cx.notify();
                    }
                    return;
                }
                "/" => {
                    if let Some(tab) = self.state.active_tab_mut() {
                        tab.toggle_comment();
                        cx.notify();
                    }
                    return;
                }
                "a" => {
                    if let Some(tab) = self.state.active_tab_mut() {
                        tab.select_all();
                        cx.notify();
                    }
                    return;
                }
                "d" => {
                    self.state.add_next_occurrence();
                    cx.notify();
                    return;
                }
                "l" if shift => {
                    self.state.select_all_occurrences();
                    cx.notify();
                    return;
                }
                "u" => {
                    self.state.cursor_undo();
                    cx.notify();
                    return;
                }
                "h" => {
                    // Ctrl+H: Show hover tooltip at cursor. The LSP round-trip
                    // (up to an 800ms timeout) runs on a background thread so a
                    // slow or hung language server never freezes the editor.
                    let Some((lines, lang, row, col, path)) = self.state.active_tab().map(|t| {
                        (
                            t.lines.clone(),
                            t.model.language.clone(),
                            t.cursor_row,
                            t.cursor_col,
                            std::path::PathBuf::from(&t.path),
                        )
                    }) else {
                        return;
                    };
                    let registry = self.state.vsx.language_services.clone();
                    let (tx, rx) = tokio::sync::oneshot::channel();
                    std::thread::spawn(move || {
                        let info = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            registry.provide_hover(&lines, &lang, row, col, Some(path.as_path()))
                        }))
                        .ok()
                        .flatten();
                        let _ = tx.send(info);
                    });
                    cx.spawn_in(window, async move |this, cx| {
                        if let Ok(info) = rx.await {
                            let _ = this.update_in(cx, |app, _w, cx| {
                                app.state.lang.hover_info = info;
                                app.state.lang.hover_row = row;
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                    return;
                }
                "r" => {
                    self.reload_workspace(window, cx);
                    return;
                }
                _ => {}
            }
        }

        // In-Editor Find Bar typing
        if self.state.find.open {
            match key {
                "escape" => {
                    self.state.find.open = false;
                    cx.notify();
                    return;
                }
                "backspace" => {
                    self.state.find.query.pop();
                    self.state.update_find_matches();
                    cx.notify();
                    return;
                }
                c if c.chars().count() == 1 && !ctrl => {
                    self.state.find.query.push_str(c);
                    self.state.update_find_matches();
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // Search panel typing
        if self.state.layout.left_open
            && self.state.layout.activity == app_state::ActivityTab::Search
        {
            match key {
                "tab" => {
                    self.search.focused_field = match self.search.focused_field {
                        panels::search::SearchFocusedField::Query => {
                            if self.search.show_replace {
                                panels::search::SearchFocusedField::Replace
                            } else if self.search.show_details {
                                panels::search::SearchFocusedField::Include
                            } else {
                                panels::search::SearchFocusedField::Query
                            }
                        }
                        panels::search::SearchFocusedField::Replace => {
                            if self.search.show_details {
                                panels::search::SearchFocusedField::Include
                            } else {
                                panels::search::SearchFocusedField::Query
                            }
                        }
                        panels::search::SearchFocusedField::Include => {
                            panels::search::SearchFocusedField::Exclude
                        }
                        panels::search::SearchFocusedField::Exclude => {
                            panels::search::SearchFocusedField::Query
                        }
                    };
                    self.state.search = self.search.clone();
                    cx.notify();
                    return;
                }
                "enter" => {
                    let root = self.state.workspace.root.clone();
                    match self.search.focused_field {
                        panels::search::SearchFocusedField::Query => {
                            self.run_workspace_search(window, cx);
                            return;
                        }
                        panels::search::SearchFocusedField::Replace => {
                            let count = self.search.replace_all(&root);
                            self.state
                                .toast_manager
                                .push_success(&format!("Replaced matches across {count} files"));
                        }
                        panels::search::SearchFocusedField::Include
                        | panels::search::SearchFocusedField::Exclude => {
                            self.run_workspace_search(window, cx);
                            return;
                        }
                    }
                    self.state.search = self.search.clone();
                    cx.notify();
                    return;
                }
                "escape" => {
                    if !self.search.query.is_empty() {
                        self.search.query.clear();
                        self.search.matches.clear();
                    } else {
                        self.state.layout.focused = app_state::FocusedPanel::Editor;
                    }
                    self.state.search = self.search.clone();
                    cx.notify();
                    return;
                }
                "backspace" => {
                     match self.search.focused_field {
                         panels::search::SearchFocusedField::Query => {
                             self.search.query.pop();
                             self.run_workspace_search(window, cx);
                             return;
                         }
                         panels::search::SearchFocusedField::Replace => {
                             self.search.replace.pop();
                         }
                         panels::search::SearchFocusedField::Include => {
                             self.search.include_pattern.pop();
                             self.run_workspace_search(window, cx);
                             return;
                         }
                         panels::search::SearchFocusedField::Exclude => {
                             self.search.exclude_pattern.pop();
                             self.run_workspace_search(window, cx);
                             return;
                         }
                     }
                     self.state.search = self.search.clone();
                     cx.notify();
                     return;
                 }
                 c if c.chars().count() == 1 && !ctrl && !alt => {
                     match self.search.focused_field {
                         panels::search::SearchFocusedField::Query => {
                             self.search.query.push_str(c);
                             self.run_workspace_search(window, cx);
                             return;
                         }
                         panels::search::SearchFocusedField::Replace => {
                             self.search.replace.push_str(c);
                         }
                         panels::search::SearchFocusedField::Include => {
                             self.search.include_pattern.push_str(c);
                             self.run_workspace_search(window, cx);
                             return;
                         }
                         panels::search::SearchFocusedField::Exclude => {
                             self.search.exclude_pattern.push_str(c);
                             self.run_workspace_search(window, cx);
                             return;
                         }
                     }
                     self.state.search = self.search.clone();
                     cx.notify();
                     return;
                 }
                _ => {}
            }
        }

        // Vector search query typing (right sidebar)
        if self.state.layout.right_open
            && self.state.layout.right_tab == crate::domain::layout::RightSidebarTab::VectorSearch
        {
            match key {
                "enter" => {
                    let root = self.state.workspace.root.clone();
                    if !self.state.vector_search.query.trim().is_empty() {
                        crate::panels::vector_search::execute_search(
                            &mut self.state.vector_search,
                            &root,
                        );
                    }
                    self.state.vector_search.query_focused = false;
                    cx.notify();
                    return;
                }
                "escape" => {
                    self.state.vector_search.query_focused = false;
                    cx.notify();
                    return;
                }
                "backspace" => {
                    self.state.vector_search.query.pop();
                    cx.notify();
                    return;
                }
                c if c.chars().count() == 1 && !ctrl && !alt => {
                    self.state.vector_search.query.push_str(c);
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // SCM panel commit message typing
        if self.state.layout.left_open
            && self.state.layout.activity == app_state::ActivityTab::SourceControl
        {
            match key {
                "enter" if ctrl => {
                    let msg = self.state.scm.commit_message.trim().to_string();
                    if msg.is_empty() {
                        self.state
                            .toast_manager
                            .push_error("Commit message cannot be empty");
                        cx.notify();
                        return;
                    }
                    self.state.scm.commit_message.clear();
                    crate::panels::scm::scm_run_async(self, window, cx, move |root| {
                        let _ = crate::panels::scm::git_cmd(root).args(["add", "-u"]).output();
                        let out = crate::panels::scm::git_cmd(root)
                            .args(["commit", "-m", &msg])
                            .output();
                        Some(crate::panels::scm::git_banner(out, "Commit created"))
                    });
                    return;
                }
                "backspace" => {
                    self.state.scm.commit_message.pop();
                    cx.notify();
                    return;
                }
                c if c.chars().count() == 1 && !ctrl => {
                    self.state.scm.commit_message.push_str(c);
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // Extensions panel marketplace search typing
        if self.state.layout.left_open
            && self.state.layout.activity == app_state::ActivityTab::Extensions
        {
            match key {
                "enter" => {
                    let query = self.state.vsx.search_query.clone();
                    self.state.vsx.is_searching = true;
                    cx.notify();
                    let q = query.clone();
                    cx.spawn_in(window, async move |this, cx| {
                        let res = cx.background_executor().spawn(async move {
                            crate::editor::vsx::manager::fetch_marketplace_raw(&q)
                        }).await;
                        let _ = this.update_in(cx, |this, _w, cx| {
                            match res {
                                Ok(entries) => {
                                    this.state.vsx.apply_search_results(&query, entries);
                                    this.state
                                        .toast_manager
                                        .push_success("Marketplace results updated");
                                }
                                Err(e) => {
                                    this.state.vsx.is_searching = false;
                                    this.state.vsx.error_message = Some(e.to_string());
                                    this.state
                                        .toast_manager
                                        .push_error(&format!("Search failed: {e}"));
                                }
                            }
                            cx.notify();
                        });
                    }).detach();
                    return;
                }
                "backspace" => {
                    self.state.vsx.search_query.pop();
                    cx.notify();
                    return;
                }
                "escape" => {
                    self.state.vsx.search_query.clear();
                    cx.notify();
                    return;
                }
                c if c.chars().count() == 1 && !ctrl => {
                    self.state.vsx.search_query.push_str(c);
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // Specs panel feature-prompt typing
        if self.state.layout.right_open
            && self.state.layout.right_tab == app_state::RightSidebarTab::Specs
        {
            match key {
                "enter" => {
                    let prompt = self.state.specs_prompt.trim().to_string();
                    if prompt.is_empty() {
                        self.state
                            .toast_manager
                            .push_warning("Describe the feature before synthesizing specs");
                    } else {
                        self.state.send_ai_prompt(&prompt);
                    }
                    cx.notify();
                    return;
                }
                "backspace" => {
                    self.state.specs_prompt.pop();
                    cx.notify();
                    return;
                }
                "escape" => {
                    self.state.specs_prompt.clear();
                    cx.notify();
                    return;
                }
                c if c.chars().count() == 1 && !ctrl => {
                    self.state.specs_prompt.push_str(c);
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // Panel-specific dispatch
        match self.state.layout.focused {
            app_state::FocusedPanel::Editor => {
                // F2 Rename Symbol
                if key == "f2" {
                    self.state.trigger_rename_for_active_tab();
                    cx.notify();
                    return;
                }

                // Shift+Alt+F: Format Document (runs off the UI thread)
                if shift && alt && key.eq_ignore_ascii_case("f") {
                    self.format_active_tab_async(window, cx);
                    return;
                }

                // Ctrl+.: Quick Fix / Code Actions
                if ctrl && (key == "." || key == ">") {
                    self.state.trigger_code_actions_for_active_tab();
                    cx.notify();
                    return;
                }

                // Shift+F12: Find All References (runs off the UI thread)
                if shift && key == "f12" {
                    self.find_references_async(window, cx);
                    return;
                }

                // F12 Go-to-Definition. The LSP round-trip (up to a 1s timeout)
                // runs on a background thread so a slow server never freezes the
                // editor; navigation is applied back on the UI thread.
                if key == "f12" && !shift {
                    let Some((lines, path_buf, current_path, row, col)) =
                        self.state.active_tab().map(|t| {
                            (
                                t.lines.clone(),
                                std::path::PathBuf::from(&t.path),
                                t.path.clone(),
                                t.cursor_row,
                                t.cursor_col,
                            )
                        })
                    else {
                        return;
                    };
                    let registry = self.state.vsx.language_services.clone();
                    let (tx, rx) = tokio::sync::oneshot::channel();
                    std::thread::spawn(move || {
                        let def = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            registry.find_definition(&lines, &path_buf, row, col)
                        }))
                        .ok()
                        .flatten();
                        let _ = tx.send(def);
                    });
                    cx.spawn_in(window, async move |this, cx| {
                        let def = rx.await.ok().flatten();
                        let _ = this.update_in(cx, |app, window, cx| {
                            match def {
                                Some(def) => {
                                    let def_path = def.file_path.to_string_lossy().to_string();
                                    if def_path == current_path {
                                        if let Some(tab) = app.state.active_tab_mut() {
                                            tab.cursor_row = def.row;
                                            tab.cursor_col = def.col;
                                            tab.model.set_cursor(def.row, def.col);
                                            if def.row < tab.scroll_row
                                                || def.row >= tab.scroll_row + 45
                                            {
                                                tab.scroll_row = def.row.saturating_sub(10);
                                            }
                                            app.state.toast_manager.push_success(&format!(
                                                "Definition: line {}",
                                                def.row + 1
                                            ));
                                        }
                                    } else {
                                        app.open_file(&def_path, window, cx);
                                        if let Some(new_tab) = app.state.active_tab_mut() {
                                            new_tab.cursor_row = def.row;
                                            new_tab.cursor_col = def.col;
                                            new_tab.model.set_cursor(def.row, def.col);
                                            new_tab.scroll_row = def.row.saturating_sub(10);
                                            app.state.toast_manager.push_success(&format!(
                                                "Navigated to {}:{}",
                                                def_path,
                                                def.row + 1
                                            ));
                                        }
                                    }
                                }
                                None => {
                                    app.state
                                        .toast_manager
                                        .push_error("No definition found");
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                    return;
                }

                if let Some(tab) = self.state.active_tab_mut() {
                    // IntelliSense popup keyboard navigation
                    if tab.model.completions.is_open {
                        match key {
                            "up" => {
                                tab.model.completions.select_prev();
                                cx.notify();
                                return;
                            }
                            "down" => {
                                tab.model.completions.select_next();
                                cx.notify();
                                return;
                            }
                            "tab" | "enter" => {
                                if let Some(item) = tab.model.completions.current_item().cloned() {
                                    let cur = (tab.cursor_row, tab.cursor_col);
                                    let start = item
                                        .replace_start
                                        .unwrap_or_else(|| tab.model.word_start_at_cursor());
                                    let is_snippet = item.insert_text.contains('$');
                                    if start != cur {
                                        let edit = crate::editor::engine::lsp::LspTextEdit {
                                            range: crate::editor::engine::lsp::LspRange {
                                                start: crate::editor::engine::lsp::LspPosition {
                                                    line: start.0,
                                                    character: start.1,
                                                },
                                                end: crate::editor::engine::lsp::LspPosition {
                                                    line: cur.0,
                                                    character: cur.1,
                                                },
                                            },
                                            new_text: if is_snippet {
                                                String::new()
                                            } else {
                                                item.insert_text.clone()
                                            },
                                        };
                                        tab.model.apply_text_edits(&[edit]);
                                        if is_snippet {
                                            tab.model.insert_snippet(&item.insert_text);
                                        }
                                    } else if is_snippet {
                                        tab.model.insert_snippet(&item.insert_text);
                                    } else {
                                        tab.model.insert_text(&item.insert_text);
                                    }
                                    tab.model.completions.close();
                                    tab.sync_from_model();
                                    tab.dirty = true;
                                    cx.notify();
                                    return;
                                }
                            }
                            "escape" => {
                                tab.model.completions.close();
                                cx.notify();
                                return;
                            }
                            _ => {}
                        }
                    }

                    // AI Inline Ghost Text acceptance
                    if tab.model.ghost_text.is_active {
                        match key {
                            "tab" => {
                                if let Some(ghost) = tab.model.ghost_text.take() {
                                    tab.model.insert_text(&ghost);
                                    tab.sync_from_model();
                                    tab.dirty = true;
                                    cx.notify();
                                    return;
                                }
                            }
                            "right" if ctrl => {
                                // Cmd/Ctrl-Right: accept one word of the suggestion.
                                if let Some((piece, rest)) = tab.model.ghost_text.split_next_word() {
                                    tab.model.insert_text(&piece); // clears the ghost
                                    tab.sync_from_model();
                                    tab.dirty = true;
                                    if !rest.is_empty() {
                                        let (r, c) = (tab.model.cursor_row(), tab.model.cursor_col());
                                        tab.model.ghost_text.set(rest, r, c);
                                    }
                                    cx.notify();
                                    return;
                                }
                            }
                            "escape" => {
                                tab.model.ghost_text.clear();
                                cx.notify();
                                return;
                            }
                            _ => {}
                        }
                    }

                    match key {
                        "enter" => {
                            tab.insert_newline();
                            cx.notify();
                        }
                        "backspace" => {
                            tab.backspace();
                            self.maybe_trigger_completions_async(None, window, cx);
                            cx.notify();
                        }
                        "delete" => {
                            tab.delete();
                            cx.notify();
                        }
                        "left" => {
                            tab.move_left();
                            cx.notify();
                        }
                        "right" => {
                            tab.move_right();
                            cx.notify();
                        }
                        "up" => {
                            tab.move_up();
                            if tab.cursor_row < tab.scroll_row {
                                tab.scroll_row = tab.cursor_row;
                            }
                            cx.notify();
                        }
                        "down" => {
                            tab.move_down();
                            if tab.cursor_row >= tab.scroll_row + 45 {
                                tab.scroll_row = tab.cursor_row.saturating_sub(44);
                            }
                            cx.notify();
                        }
                        "pageup" => {
                            tab.scroll_row = tab.scroll_row.saturating_sub(35);
                            tab.cursor_row = tab.cursor_row.saturating_sub(35);
                            cx.notify();
                        }
                        "pagedown" => {
                            let max = tab.lines.len().saturating_sub(1);
                            tab.scroll_row = (tab.scroll_row + 35).min(max);
                            tab.cursor_row = (tab.cursor_row + 35).min(max);
                            cx.notify();
                        }
                        "tab" => {
                            if tab.model.snippet_session.is_some() {
                                tab.model.step_snippet_tab_stop(shift);
                                tab.cursor_row = tab.model.cursor_row();
                                tab.cursor_col = tab.model.cursor_col();
                                cx.notify();
                                return;
                            }
                            tab.insert_char(' ');
                            tab.insert_char(' ');
                            tab.insert_char(' ');
                            tab.insert_char(' ');
                            cx.notify();
                        }
                        "escape" => {
                            tab.model.completions.close();
                            tab.model.ghost_text.clear();
                            tab.model.snippet_session = None;
                            tab.clear_secondary_cursors();
                            self.state.lang.hover_info = None;
                            cx.notify();
                        }
                        c if c.chars().count() == 1 && !ctrl => {
                            let typed = c.chars().next();
                            if let Some(ch) = typed {
                                tab.insert_char(ch);
                            }
                            self.maybe_trigger_completions_async(typed, window, cx);
                            self.schedule_ghost_text(window, cx);
                            cx.notify();
                        }
                        _ => {}
                    }
                }
            }
            app_state::FocusedPanel::Terminal => {
                if self.state.terminal.warp_mode {
                    match key {
                        "enter" => {
                            // A running block consumes Enter as stdin (answering
                            // a prompt); otherwise Enter runs the typed command.
                            if self.state.terminal.active_running_block_id().is_some() {
                                self.state.terminal.send_input_to_running_block();
                            } else {
                                let cmd = self.state.terminal.input.clone();
                                self.state.execute_terminal_command(&cmd);
                            }
                            cx.notify();
                        }
                        "up" => {
                            self.state.terminal.history_prev();
                            cx.notify();
                        }
                        "down" => {
                            self.state.terminal.history_next();
                            cx.notify();
                        }
                        "left" => {
                            self.state.terminal.caret_left();
                            cx.notify();
                        }
                        "right" => {
                            self.state.terminal.caret_right();
                            cx.notify();
                        }
                        "home" => {
                            self.state.terminal.caret_home();
                            cx.notify();
                        }
                        "end" => {
                            self.state.terminal.caret_end();
                            cx.notify();
                        }
                        "delete" => {
                            self.state.terminal.delete();
                            cx.notify();
                        }
                        "backspace" => {
                            self.state.terminal.backspace();
                            cx.notify();
                        }
                        "a" if ctrl => {
                            self.state.terminal.caret_home();
                            cx.notify();
                        }
                        "e" if ctrl => {
                            self.state.terminal.caret_end();
                            cx.notify();
                        }
                        "w" if ctrl => {
                            self.state.terminal.delete_word_back();
                            cx.notify();
                        }
                        "u" if ctrl => {
                            self.state.terminal.kill_to_start();
                            cx.notify();
                        }
                        "k" if ctrl => {
                            self.state.terminal.kill_to_end();
                            cx.notify();
                        }
                        "c" if ctrl => {
                            // Interrupt the running block if any; else clear the line.
                            if !self.state.terminal.interrupt_running_block() {
                                self.state.terminal.set_input(String::new());
                            }
                            cx.notify();
                        }
                        "l" if ctrl => {
                            self.state.terminal.clear();
                            self.state.terminal.clear_blocks();
                            cx.notify();
                        }
                        "v" if ctrl => {
                            if let Some(item) = cx.read_from_clipboard() {
                                if let Some(text) = item.text() {
                                    self.state.terminal.insert(&text);
                                    cx.notify();
                                }
                            }
                        }
                        c if c.chars().count() == 1 && !ctrl && !alt => {
                            self.state.terminal.insert(c);
                            cx.notify();
                        }
                        _ => {}
                    }
                } else {
                    // Authentic interactive PTY terminal passthrough
                    let pty = self.state.ensure_pty();
                    if let Some(ref pty) = pty {
                        match key {
                            "enter" => {
                                let _ = pty.write_raw(b"\r");
                                self.state.terminal.input.clear();
                            }
                            "backspace" => {
                                let _ = pty.write_raw(b"\x08");
                            }
                            "tab" => {
                                let _ = pty.write_raw(b"\t");
                            }
                            "up" => {
                                let _ = pty.write_raw(b"\x1b[A");
                            }
                            "down" => {
                                let _ = pty.write_raw(b"\x1b[B");
                            }
                            "right" => {
                                let _ = pty.write_raw(b"\x1b[C");
                            }
                            "left" => {
                                let _ = pty.write_raw(b"\x1b[D");
                            }
                            "home" => {
                                let _ = pty.write_raw(b"\x1b[H");
                            }
                            "end" => {
                                let _ = pty.write_raw(b"\x1b[F");
                            }
                            "delete" => {
                                let _ = pty.write_raw(b"\x1b[3~");
                            }
                            "pageup" => {
                                let _ = pty.write_raw(b"\x1b[5~");
                            }
                            "pagedown" => {
                                let _ = pty.write_raw(b"\x1b[6~");
                            }
                            "escape" => {
                                let _ = pty.write_raw(b"\x1b");
                            }
                            "c" if ctrl => {
                                let _ = pty.send_interrupt();
                                self.state.terminal.input.clear();
                            }
                            "d" if ctrl => {
                                let _ = pty.write_raw(b"\x04");
                            }
                            "l" if ctrl => {
                                let _ = pty.write_raw(b"\x0c");
                                self.state.terminal.clear();
                                self.state.terminal.clear_blocks();
                            }
                            "z" if ctrl => {
                                let _ = pty.write_raw(b"\x1a");
                            }
                            "a" if ctrl => {
                                let _ = pty.write_raw(b"\x01");
                            }
                            "e" if ctrl => {
                                let _ = pty.write_raw(b"\x05");
                            }
                            "u" if ctrl => {
                                let _ = pty.write_raw(b"\x15");
                            }
                            "k" if ctrl => {
                                let _ = pty.write_raw(b"\x0b");
                            }
                            "w" if ctrl => {
                                let _ = pty.write_raw(b"\x17");
                            }
                            "r" if ctrl => {
                                let _ = pty.write_raw(b"\x12");
                            }
                            "v" if ctrl => {
                                if let Some(item) = cx.read_from_clipboard() {
                                    if let Some(text) = item.text() {
                                        let _ = pty.write_input(&text);
                                    }
                                }
                            }
                            c if c.chars().count() == 1 && !ctrl && !alt => {
                                let _ = pty.write_input(c);
                            }
                            _ => {}
                        }
                    }
                    cx.notify();
                }
            },
            app_state::FocusedPanel::Composer => {
                if let Some(edit_idx) = self.state.chat.editing_msg_idx {
                    match key {
                        "v" if ctrl => {
                            if let Some(item) = cx.read_from_clipboard() {
                                if let Some(text) = item.text() {
                                    self.state.chat.edit_msg_input.push_str(&text);
                                    cx.notify();
                                }
                            }
                        }
                        "u" if ctrl => {
                            self.state.chat.edit_msg_input.clear();
                            cx.notify();
                        }
                        "enter" if shift => {
                            self.state.chat.edit_msg_input.push('\n');
                            cx.notify();
                        }
                        "enter" => {
                            self.state.save_and_resend_message(edit_idx);
                            cx.notify();
                        }
                        "space" => {
                            self.state.chat.edit_msg_input.push(' ');
                            cx.notify();
                        }
                        "tab" => {
                            self.state.chat.edit_msg_input.push_str("  ");
                            cx.notify();
                        }
                        "backspace" if ctrl => {
                            if let Some(idx) = self.state.chat.edit_msg_input.rfind(|c: char| c.is_whitespace()) {
                                self.state.chat.edit_msg_input.truncate(idx);
                            } else {
                                self.state.chat.edit_msg_input.clear();
                            }
                            cx.notify();
                        }
                        "backspace" => {
                            self.state.chat.edit_msg_input.pop();
                            cx.notify();
                        }
                        "escape" => {
                            self.state.cancel_edit_message();
                            cx.notify();
                        }
                        c if c.chars().count() == 1 && !ctrl && !alt => {
                            self.state.chat.edit_msg_input.push_str(c);
                            cx.notify();
                        }
                        _ => {}
                    }
                } else {
                    match key {
                        "v" if ctrl => {
                            if let Some(item) = cx.read_from_clipboard() {
                                if let Some(text) = item.text() {
                                    self.state.chat.composer.push_str(&text);
                                    cx.notify();
                                }
                            }
                        }
                        "a" if ctrl => {
                            // Quick clear or highlight
                            cx.notify();
                        }
                        "up" | "down" if crate::panels::slash::query(&self.state.chat.composer).is_some() => {
                            let hits = crate::panels::slash::matches(
                                crate::panels::slash::query(&self.state.chat.composer).unwrap_or(""),
                            )
                            .len();
                            if hits > 0 {
                                let cur = self.state.chat.slash_selected.min(hits - 1);
                                self.state.chat.slash_selected = if key == "up" {
                                    (cur + hits - 1) % hits
                                } else {
                                    (cur + 1) % hits
                                };
                            }
                            cx.notify();
                        }
                        "u" if ctrl => {
                            self.state.chat.composer.clear();
                            cx.notify();
                        }
                        "enter" if shift => {
                            self.state.chat.composer.push('\n');
                            cx.notify();
                        }
                        "enter" => {
                            // A slash command runs instead of being sent to the
                            // model; the highlighted entry wins when the
                            // palette is open, otherwise an exact name does.
                            let typed = self.state.chat.composer.clone();
                            if let Some(action) = self.state.slash_selection(&typed) {
                                self.state.run_slash_command(action);
                                cx.notify();
                            } else if !typed.trim().is_empty() {
                                self.state.send_ai_prompt(&typed);
                                cx.notify();
                            }
                        }
                        "space" => {
                            self.state.chat.composer.push(' ');
                            cx.notify();
                        }
                        "tab" => {
                            self.state.chat.composer.push_str("  ");
                            cx.notify();
                        }
                        "backspace" if ctrl => {
                            // Pop last word
                            if let Some(idx) = self.state.chat.composer.rfind(|c: char| c.is_whitespace()) {
                                self.state.chat.composer.truncate(idx);
                            } else {
                                self.state.chat.composer.clear();
                            }
                            cx.notify();
                        }
                        "backspace" => {
                            self.state.chat.composer.pop();
                            cx.notify();
                        }
                        "escape" => {
                            if self.state.chat.thinking {
                                self.state.cancel_ai_turn();
                            } else {
                                self.state.layout.focused = app_state::FocusedPanel::Editor;
                            }
                            cx.notify();
                        }
                        c if c.chars().count() == 1 && !ctrl && !alt => {
                            self.state.chat.composer.push_str(c);
                            cx.notify();
                        }
                        _ => {}
                    }
                }
            }
            app_state::FocusedPanel::DeviceMirror => {
                let dev_udid = crate::panels::apex::get_apex_state()
                    .lock()
                    .ok()
                    .and_then(|g| g.connected_devices.first().map(|d| d.udid.clone()));
                if let Some(u) = dev_udid {
                    if ctrl && (key == "v" || key == "V") {
                        if let Some(item) = cx.read_from_clipboard() {
                            if let Some(text) = item.text() {
                                crate::panels::apex::paste_clipboard_to_device_background(u.clone(), text.clone());
                                crate::panels::apex::send_device_text_background(u, text);
                            }
                        }
                        cx.notify();
                        return;
                    }

                    match key {
                        "backspace" | "Backspace" => {
                            crate::panels::apex::send_device_key_background(u, "Backspace".to_string());
                        }
                        "enter" | "Enter" | "return" => {
                            crate::panels::apex::send_device_key_background(u, "Enter".to_string());
                        }
                        "escape" | "Escape" => {
                            crate::panels::apex::send_device_hardware_button_background(u, "home");
                        }
                        "tab" | "Tab" => {
                            crate::panels::apex::send_device_key_background(u, "Tab".to_string());
                        }
                        "space" | "Space" => {
                            crate::panels::apex::send_device_text_background(u, " ".to_string());
                        }
                        "left" | "ArrowLeft" => {
                            crate::panels::apex::send_device_key_background(u, "ArrowLeft".to_string());
                        }
                        "right" | "ArrowRight" => {
                            crate::panels::apex::send_device_key_background(u, "ArrowRight".to_string());
                        }
                        "up" | "ArrowUp" => {
                            crate::panels::apex::send_device_key_background(u, "ArrowUp".to_string());
                        }
                        "down" | "ArrowDown" => {
                            crate::panels::apex::send_device_key_background(u, "ArrowDown".to_string());
                        }
                        c if c.chars().count() == 1 && !ctrl && !alt => {
                            crate::panels::apex::send_device_text_background(u, c.to_string());
                        }
                        _ => {}
                    }
                    cx.notify();
                }
            }
            _ => {}
        }
    }
}

pub fn app_main() {
    // TEMP-DIAG: a stack overflow (0xC00000FD) is a hard SEH abort, not a Rust
    // panic, so the panic hook above never runs and no backtrace is recorded.
    // Install a vectored exception handler that, on a stack overflow, writes a
    // full minidump next to the exe (vscodium-rust-crash.dmp) so the exact
    // recursion can be read with a debugger. Remove once the overflow is fixed.
    #[cfg(windows)]
    unsafe {
        extern "system" {
            fn AddVectoredExceptionHandler(First: u32, Handler: *const u8) -> *const u8;
        }
        // On a stack overflow the thread's own stack is dead, so the handler
        // must not recurse or grow it. It writes a full minidump on a fresh
        // 1 MiB stack so the recursion can be read in a debugger.
        unsafe extern "system" fn on_seh(info: *const u8) -> i32 {
            const EXCEPTION_STACK_OVERFLOW: i32 = -1073741571; // 0xC00000FD
            const EXCEPTION_CONTINUE_SEARCH: i32 = -1;
            if *info.cast::<i32>() != EXCEPTION_STACK_OVERFLOW {
                return EXCEPTION_CONTINUE_SEARCH;
            }
            const STACK_SZ: usize = 1024 * 1024;
            extern "system" {
                fn CreateThread(
                    SecurityAttributes: *const u8,
                    StackSize: usize,
                    StartAddress: *const u8,
                    Parameter: *const u8,
                    CreationFlags: u32,
                    ThreadId: *mut u32,
                ) -> *mut u8;
            }
            unsafe extern "system" fn dump_thread(_param: *const u8) -> u32 {
                extern "system" {
                    fn GetCurrentProcess() -> *const u8;
                    fn GetCurrentProcessId() -> u32;
                    fn CreateFileW(
                        Filename: *const u16,
                        DesiredAccess: u32,
                        ShareMode: u32,
                        SecurityAttributes: *const u8,
                        CreationDisposition: u32,
                        FlagsAndAttributes: u32,
                        TemplateFile: *const u8,
                    ) -> *mut u8;
                    fn CloseHandle(HANDLE: *mut u8) -> i32;
                    fn MiniDumpWriteDump(
                        Process: *const u8,
                        ProcessId: u32,
                        HFile: *mut u8,
                        DumpType: u32,
                        ExceptionParam: *const u8,
                        UserStreamParam: *const u8,
                        CallbackParam: *const u8,
                    ) -> i32;
                }
                let dump_path = std::env::current_exe()
                    .ok()
                    .map(|p| p.with_extension("crash.dmp"))
                    .unwrap_or_else(|| std::path::PathBuf::from("C:\\vscodium-rust-crash.dmp"));
                let w: Vec<u16> = dump_path
                    .to_string_lossy()
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let hfile = CreateFileW(w.as_ptr(), 0x40000000, 0, std::ptr::null(), 2, 0x80, std::ptr::null());
                if !hfile.is_null() {
                    let ok = MiniDumpWriteDump(
                        GetCurrentProcess(),
                        GetCurrentProcessId(),
                        hfile,
                        0x4 | 0x10,
                        std::ptr::null(),
                        std::ptr::null(),
                        std::ptr::null(),
                    );
                    CloseHandle(hfile);
                    let _ = std::fs::write(
                        std::env::temp_dir().join("vscodium_seh_dump.txt"),
                        format!("dump ok={} path={}\n", ok, dump_path.display()),
                    );
                }
                0
            }
            let handle = CreateThread(std::ptr::null(), STACK_SZ, dump_thread as *const u8, std::ptr::null(), 0, std::ptr::null_mut());
            let _ = handle;
            EXCEPTION_CONTINUE_SEARCH
        }
        AddVectoredExceptionHandler(1, on_seh as *const u8);
    }

    std::panic::set_hook(Box::new(|info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            *s
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.as_str()
        } else {
            "unknown panic payload"
        };
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        let log_msg = format!(
            "VSCodium Rust PANIC at {}:\n{}\n\nBacktrace:\n{:?}\n",
            location, payload, backtrace
        );

        if let Some(home) = dirs::home_dir() {
            let dir = home.join(".vscodium-rust");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("crash.log"), &log_msg);
        }
        let temp_crash = std::env::temp_dir().join("vscodium_rust_crash.log");
        let _ = std::fs::write(temp_crash, &log_msg);
        eprintln!("{log_msg}");
    }));

    let args: Vec<String> = std::env::args().collect();
    let initial_path = args.iter().skip(1).find_map(|arg| {
        if arg.starts_with("--") || arg.starts_with("-") {
            None
        } else {
            let p = std::path::PathBuf::from(arg);
            if p.exists() {
                Some(p)
            } else {
                None
            }
        }
    });

    let exe_path = std::env::current_exe().unwrap_or_default();
    let exe_name = exe_path.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();

    if exe_name.contains("vscodium-ip-panel") || exe_name.contains("ip-panel") || args.iter().any(|a| a == "--device-window" || a == "--zoom" || a == "--bounty-window") {
        let udid = std::env::var("IPHONE_UDID").unwrap_or_else(|_| "auto".to_string());
        panels::daemon_supervisor::start_auto_daemon_supervisor(udid);
        panels::device_window::run_device_mirror_app();
        return;
    }
    // Built-in local AI becomes the default backend when nothing else is
    // configured; this must run before Akashic reads LEMONADE_URL.
    ::engine::domain::ai::local_runtime::manager::autostart();
    ::engine::akashic::route_local_backend();
    gpui_kit::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            let window_bounds = Some(WindowBounds::centered(size(px(1300.0), px(860.0)), cx));
            let init_path_capture = initial_path.clone();
            cx.open_window(
                WindowOptions {
                    window_bounds,
                    // A transparent titlebar, not `None`.
                    //
                    // `None` asks for a window with no titlebar at all, which
                    // on macOS drops `NSWindowStyleMask::Titled` — and with it
                    // the green fullscreen button and the native resize edges.
                    // The app draws its own chrome on top; keeping the frame
                    // transparent gives it the same look while leaving
                    // fullscreen, resize and window snapping working.
                    titlebar: Some(TitlebarOptions {
                        appears_transparent: true,
                        // Clear of the custom chrome the app draws.
                        traffic_light_position: Some(point(px(12.0), px(12.0))),
                        ..Default::default()
                    }),
                    is_movable: true,
                    is_resizable: true,
                    window_min_size: Some(size(px(800.0), px(600.0))),
                    ..Default::default()
                },
                move |window, cx| {
                    let view = cx.new(|cx| HadesAppView::new(window, init_path_capture.clone(), cx));
                    cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
                },
            )
            .expect("Failed to create native GPUI window");
        });
    ::engine::domain::ai::local_runtime::manager::stop();
}
