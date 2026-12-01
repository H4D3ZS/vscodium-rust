use crate::app_state::HadesNativeState;
use crate::panels::traits::WorkbenchPanel;
use crate::ui::icons::{icon_12, ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub struct PyTorchStudioPanel;

impl WorkbenchPanel for PyTorchStudioPanel {
    fn id(&self) -> &'static str {
        "pytorch"
    }

    fn title(&self) -> &'static str {
        "PyTorch ML Studio"
    }

    fn icon(&self) -> IconName {
        IconName::Flame
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_pytorch_panel(state, cx).into_any_element()
    }
}

/// Discovered workspace machine learning assets for user training workflows.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceMlAssets {
    pub python_env: Option<String>,
    pub training_scripts: Vec<String>,
    pub dataset_files: Vec<String>,
    pub checkpoints: Vec<String>,
    pub active_user_run: Option<UserTrainingRun>,
}

/// Telemetry structure for user-initiated training runs (e.g. from runs/progress.json).
#[derive(Clone, Debug, serde::Deserialize)]
pub struct UserTrainingRun {
    pub name: String,
    pub step: usize,
    pub total_steps: usize,
    pub progress_pct: f32,
    pub loss: f32,
    pub speed: Option<String>,
    pub eta: Option<String>,
}

pub fn scan_workspace_ml_assets(root: &std::path::Path) -> WorkspaceMlAssets {
    let mut assets = WorkspaceMlAssets::default();

    // 1. Detect Python virtual environment in user workspace
    if root.join(".venv").exists() {
        assets.python_env = Some(".venv (Virtualenv)".to_string());
    } else if root.join("venv").exists() {
        assets.python_env = Some("venv (Virtualenv)".to_string());
    } else if root.join("environment.yml").exists() || root.join("conda.yaml").exists() {
        assets.python_env = Some("Conda Environment".to_string());
    }

    // 2. Detect active user training run emitted to workspace runs/progress.json
    let user_run_file = root.join("runs").join("progress.json");
    if let Ok(content) = std::fs::read_to_string(&user_run_file) {
        if let Ok(run) = serde_json::from_str::<UserTrainingRun>(&content) {
            assets.active_user_run = Some(run);
        }
    }

    // 3. Scan workspace root for user ML scripts and directories
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                if file_name.ends_with(".py")
                    && (file_name.contains("train")
                        || file_name.contains("finetune")
                        || file_name.contains("eval")
                        || file_name.contains("model"))
                {
                    assets.training_scripts.push(file_name.to_string());
                }
                if (file_name == "checkpoints" || file_name == "models" || file_name == "runs")
                    && path.is_dir()
                {
                    assets.checkpoints.push(file_name.to_string());
                }
            }
        }
    }

    // 4. Scan data/ directory for user datasets
    let data_dir = root.join("data");
    if let Ok(entries) = std::fs::read_dir(data_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.ends_with(".jsonl") || name.ends_with(".csv") || name.ends_with(".parquet") {
                    assets.dataset_files.push(format!("data/{name}"));
                }
            }
        }
    }

    assets
}

static PYTORCH_ASSETS_CACHE: std::sync::OnceLock<std::sync::Mutex<Option<(std::time::Instant, std::path::PathBuf, WorkspaceMlAssets)>>> =
    std::sync::OnceLock::new();

pub fn cached_workspace_ml_assets(root: &std::path::Path) -> WorkspaceMlAssets {
    let cache = PYTORCH_ASSETS_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((instant, ref cached_root, ref assets)) = *guard {
            if cached_root.as_path() == root && instant.elapsed() < std::time::Duration::from_secs(5) {
                return assets.clone();
            }
        }
    }
    let scanned = scan_workspace_ml_assets(root);
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((std::time::Instant::now(), root.to_path_buf(), scanned.clone()));
    }
    scanned
}

pub fn render_pytorch_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let assets = cached_workspace_ml_assets(&state.workspace.root);

    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_sidebar)
        // ── Top Header ──
        .child(
            div()
                .flex()
                .flex_col()
                .p_3()
                .border_b_1()
                .border_color(theme.border_subtle)
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(ui_icon(IconName::Flame, 16.0, rgb(0xee4c2c))) // PyTorch Orange
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child("PYTORCH ML STUDIO"),
                                ),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(if assets.python_env.is_some() { rgb(0x132a1e) } else { theme.bg_raised })
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if assets.python_env.is_some() { theme.status_green } else { theme.text_subtle })
                                .child(assets.python_env.clone().unwrap_or_else(|| "System Python".to_string())),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("Train, fine-tune, and evaluate your machine learning models on workspace datasets."),
                ),
        )
        // ── Main Body: User Run Telemetry or Workspace ML Dashboard ──
        .child(
            div()
                .id("pytorch_studio_scroll")
                .flex()
                .flex_col()
                .flex_1()
                .p_3()
                .gap_3()
                .overflow_y_scroll()
                .children(assets.active_user_run.as_ref().map(|run| {
                    let pct = run.progress_pct.clamp(0.0, 100.0);
                    div()
                        .flex()
                        .flex_col()
                        .p_3()
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.accent)
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child(format!("Active User Run: {}", run.name)),
                                )
                                .child(
                                    div()
                                        .font_family("Cascadia Code, Consolas, monospace")
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.accent)
                                        .child(format!("{:.1}% (Step {}/{})", pct, run.step, run.total_steps)),
                                ),
                        )
                        // Progress Bar Track
                        .child(
                            div()
                                .w_full()
                                .h(px(8.0))
                                .rounded(px(4.0))
                                .bg(rgb(0x181e2b))
                                .child(
                                    div()
                                        .h_full()
                                        .rounded(px(4.0))
                                        .bg(rgb(0xee4c2c))
                                        .w(relative(pct / 100.0)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(format!("Loss: {:.4}", run.loss))
                                .child(run.eta.clone().unwrap_or_else(|| "Running".to_string())),
                        )
                }))
                // ── Card 1: Workspace ML Assets ──
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .p_2p5()
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child("Workspace ML Assets"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child(format!("{} scripts · {} datasets", assets.training_scripts.len(), assets.dataset_files.len())),
                                ),
                        )
                        .child(
                            if assets.training_scripts.is_empty() && assets.dataset_files.is_empty() {
                                div()
                                    .p_2()
                                    .rounded(px(4.0))
                                    .bg(theme.bg_raised)
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .child("No training scripts detected in workspace root. Create a train.py or finetune.py script to begin.")
                                    .into_any_element()
                            } else {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .children(assets.training_scripts.iter().map(|script| {
                                        let script_cmd = format!("python {script}");
                                        let script_name = script.clone();
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .p_1p5()
                                            .rounded(px(3.0))
                                            .bg(theme.bg_raised)
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .child(icon_12(IconName::FileCode, rgb(0xee4c2c)))
                                                    .child(
                                                        div()
                                                            .font_family("Cascadia Code, Consolas, monospace")
                                                            .text_xs()
                                                            .text_color(theme.text_primary)
                                                            .child(script_name),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded(px(3.0))
                                                    .cursor_pointer()
                                                    .bg(theme.accent)
                                                    .hover(|s| s.bg(theme.accent_hover))
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgb(0xffffff))
                                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                                        this.state.execute_terminal_command(&script_cmd);
                                                        this.state.toast_manager.push_info(&format!("Launched {script_cmd} in terminal"));
                                                        cx.notify();
                                                    }))
                                                    .child("▶ Run"),
                                            )
                                    }))
                                    .into_any_element()
                            }
                        )
                )
                // ── Card 2: Training Environment & Acceleration Tools ──
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .p_2p5()
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("Acceleration & Quick Launch"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .children([
                                    ("Accelerate Distributed", "accelerate launch train.py", "HuggingFace multi-GPU/FSDP launcher"),
                                    ("PyTorch Distributed (Torchrun)", "torchrun --nproc_per_node=auto train.py", "Native PyTorch DDP cluster launcher"),
                                    ("TensorBoard Metrics", "tensorboard --logdir runs", "Launch local experiment visualization"),
                                ].into_iter().map(|(title, cmd, desc)| {
                                    let cmd_str = cmd.to_string();
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .p_2()
                                        .rounded(px(4.0))
                                        .bg(theme.bg_raised)
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap_0p5()
                                                .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(theme.text_primary).child(title))
                                                .child(div().text_xs().text_color(theme.text_muted).child(desc)),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py_1()
                                                .rounded(px(3.0))
                                                .cursor_pointer()
                                                .bg(theme.bg_composer)
                                                .border_1()
                                                .border_color(theme.border_subtle)
                                                .hover(|s| s.bg(theme.bg_hover))
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                                    this.state.execute_terminal_command(&cmd_str);
                                                    this.state.toast_manager.push_info(&format!("Dispatched '{cmd_str}'"));
                                                    cx.notify();
                                                }))
                                                .child("Launch"),
                                        )
                                }))
                        )
                )
                // ── Card 3: Terminal Shortcut ──
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .p_2p5()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(ui_icon(IconName::Terminal, 14.0, theme.accent))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("Custom arguments? Open the integrated terminal to run any PyTorch command."),
                                ),
                        )
                        .child(
                            div()
                                .px_2p5()
                                .py_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(theme.accent)
                                .hover(|s| s.bg(theme.accent_hover))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                                    this.state.layout.bottom_tab =
                                        crate::domain::layout::BottomPanelTab::Terminal;
                                    this.state.layout.bottom_open = true;
                                    this.state.layout.focused = crate::domain::layout::FocusedPanel::Terminal;
                                    cx.notify();
                                }))
                                .child("Open Terminal"),
                        )
                )
        )
}
