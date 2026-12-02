use crate::app_state::HadesNativeState;
use crate::ui::icons::{icon_12, icon_14, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::path::{Path, PathBuf};

pub use crate::domain::project_tasks::VsCodeTask;

/// A VS Code launch configuration defined in `.vscode/launch.json`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VsCodeLaunchConfig {
    pub name: String,
    #[serde(rename = "type", default)]
    pub config_type: Option<String>,
    #[serde(default)]
    pub request: Option<String>,
    #[serde(default)]
    pub program: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(rename = "preLaunchTask", default)]
    pub pre_launch_task: Option<String>,
    #[serde(rename = "adapterPath", default)]
    pub adapter_path: Option<String>,
}

/// Context used for VS Code variable substitution.
#[derive(Clone, Debug, Default)]
pub struct VarContext {
    pub workspace_folder: Option<String>,
    pub file: Option<String>,
    pub line_number: Option<usize>,
    pub selected_text: Option<String>,
    pub exec_path: Option<String>,
}

/// Strip C-style comments (`//` and `/* ... */`) and trailing commas from JSONC.
pub fn strip_jsonc(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut in_string = false;
    let mut string_escape = false;

    while i < len {
        let ch = chars[i];

        if in_string {
            out.push(ch);
            if string_escape {
                string_escape = false;
            } else if ch == '\\' {
                string_escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }

        if ch == '"' {
            in_string = true;
            out.push(ch);
            i += 1;
            continue;
        }

        // Check single-line comment `//`
        if ch == '/' && i + 1 < len && chars[i + 1] == '/' {
            i += 2;
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }

        // Check multi-line comment `/* ... */`
        if ch == '/' && i + 1 < len && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < len && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2; // Skip `*/`
            continue;
        }

        out.push(ch);
        i += 1;
    }

    // Best effort: remove trailing commas before closing braces/brackets
    clean_trailing_commas(&out)
}

fn clean_trailing_commas(s: &str) -> String {
    let mut cleaned = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut in_string = false;

    while i < len {
        let ch = chars[i];
        if ch == '"' {
            in_string = !in_string;
            cleaned.push(ch);
            i += 1;
            continue;
        }

        if !in_string && ch == ',' {
            // Peek forward to see if the next non-whitespace char is '}' or ']'
            let mut j = i + 1;
            while j < len && chars[j].is_whitespace() {
                j += 1;
            }
            if j < len && (chars[j] == '}' || chars[j] == ']') {
                i += 1;
                continue; // Skip the trailing comma
            }
        }

        cleaned.push(ch);
        i += 1;
    }

    cleaned
}

/// Substitute VS Code variables (`${workspaceFolder}`, `${file}`, etc.).
pub fn substitute_vars(template: &str, ctx: &VarContext) -> String {
    if template.is_empty() {
        return String::new();
    }

    let ws = ctx.workspace_folder.as_deref().unwrap_or("");
    let file = ctx.file.as_deref().unwrap_or("");
    let sep = if file.contains('\\') || ws.contains('\\') {
        "\\"
    } else {
        "/"
    };

    let file_path = Path::new(file);
    let ws_path = Path::new(ws);

    let basename = file_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let stem = file_path
        .file_stem()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let ext = file_path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let dirname = file_path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let dirname_basename = Path::new(&dirname)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    let ws_basename = ws_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    let relative_file = if !file.is_empty() && !ws.is_empty() && file.starts_with(ws) {
        let trimmed = &file[ws.len()..];
        trimmed.trim_start_matches(['/', '\\']).to_string()
    } else {
        file.to_string()
    };
    let relative_dirname = Path::new(&relative_file)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    let line_str = ctx.line_number.map(|l| l.to_string()).unwrap_or_default();
    let selected = ctx.selected_text.as_deref().unwrap_or("");
    let exec = ctx.exec_path.as_deref().unwrap_or("");

    let mut result = String::with_capacity(template.len());
    let mut rest = template;

    while let Some(start_pos) = rest.find("${") {
        result.push_str(&rest[..start_pos]);
        let after_start = &rest[start_pos + 2..];
        if let Some(end_pos) = after_start.find('}') {
            let var_expr = &after_start[..end_pos];
            let replacement = if let Some(env_name) = var_expr.strip_prefix("env:") {
                std::env::var(env_name).unwrap_or_default()
            } else {
                match var_expr {
                    "workspaceFolder" | "cwd" => ws.to_string(),
                    "workspaceFolderBasename" => ws_basename.clone(),
                    "file" => file.to_string(),
                    "fileWorkspaceFolder" => ws.to_string(),
                    "fileBasename" => basename.clone(),
                    "fileBasenameNoExtension" => stem.clone(),
                    "fileExtname" => ext.clone(),
                    "fileDirname" => dirname.clone(),
                    "fileDirnameBasename" => dirname_basename.clone(),
                    "relativeFile" => relative_file.clone(),
                    "relativeFileDirname" => relative_dirname.clone(),
                    "lineNumber" => line_str.clone(),
                    "selectedText" => selected.to_string(),
                    "execPath" => exec.to_string(),
                    "pathSeparator" | "/" => sep.to_string(),
                    other => format!("${{{other}}}"),
                }
            };
            result.push_str(&replacement);
            rest = &after_start[end_pos + 1..];
        } else {
            result.push_str(&rest[start_pos..]);
            break;
        }
    }
    result.push_str(rest);
    result
}

/// Construct full command string for a task with argument quotation.
pub fn build_task_command(task: &VsCodeTask, ctx: &VarContext) -> String {
    let cmd = substitute_vars(task.command.as_deref().unwrap_or(""), ctx);
    if task.args.is_empty() {
        return cmd;
    }

    let mut parts = vec![cmd];
    for arg in &task.args {
        let resolved = substitute_vars(arg, ctx);
        if resolved.contains(' ') && !resolved.starts_with('"') {
            parts.push(format!("\"{resolved}\""));
        } else {
            parts.push(resolved);
        }
    }
    parts.join(" ")
}

/// Parse `.vscode/tasks.json` string into a list of tasks.
pub fn parse_tasks_json(raw: &str) -> Vec<VsCodeTask> {
    let sanitized = strip_jsonc(raw);
    #[derive(serde::Deserialize)]
    struct TasksFile {
        #[serde(default)]
        tasks: Vec<serde_json::Value>,
    }

    let Ok(file) = serde_json::from_str::<TasksFile>(&sanitized) else {
        return Vec::new();
    };
    file.tasks.into_iter().filter_map(parse_task).collect()
}

fn parse_task(mut value: serde_json::Value) -> Option<VsCodeTask> {
    let task = value.as_object_mut()?;
    if let Some(cwd) = task
        .get("options")
        .and_then(|options| options.get("cwd"))
        .cloned()
    {
        task.entry("cwd").or_insert(cwd);
    }
    if let Some(serde_json::Value::Object(group)) = task.get("group").cloned() {
        if let Some(default) = group.get("isDefault") {
            task.entry("isDefault").or_insert_with(|| default.clone());
        }
        task.insert(
            "group".into(),
            group.get("kind").cloned().unwrap_or_default(),
        );
    }
    serde_json::from_value(value).ok()
}

/// Parse `.vscode/launch.json` string into a list of launch configs.
pub fn parse_launch_json(raw: &str) -> Vec<VsCodeLaunchConfig> {
    let sanitized = strip_jsonc(raw);
    #[derive(serde::Deserialize)]
    struct LaunchFile {
        #[serde(default)]
        configurations: Vec<VsCodeLaunchConfig>,
    }

    serde_json::from_str::<LaunchFile>(&sanitized)
        .map(|f| f.configurations)
        .unwrap_or_default()
}

/// State of the Run & Debug configuration manager.
#[derive(Clone, Debug, Default)]
pub struct RunConfigsState {
    pub tasks: Vec<VsCodeTask>,
    pub launch_configs: Vec<VsCodeLaunchConfig>,
    pub selected_launch_index: usize,
    pub is_tasks_collapsed: bool,
    pub is_launch_collapsed: bool,
    pub last_status: Option<(String, bool, String)>, // (label, ok, message)
    /// True when no `.vscode/tasks.json` exists and the listed tasks were
    /// generated from the detected workspace layout.
    pub tasks_are_generated: bool,
    /// True when no `.vscode/launch.json` exists and the listed launch configs
    /// were generated from the detected workspace layout.
    pub launch_configs_are_generated: bool,
}

impl RunConfigsState {
    pub fn new(workspace_root: &Path) -> Self {
        let mut state = Self::default();
        state.reload(workspace_root);
        state
    }

    pub fn reload(&mut self, workspace_root: &Path) {
        let vscode_dir = workspace_root.join(".vscode");
        let tasks_path = vscode_dir.join("tasks.json");
        let launch_path = vscode_dir.join("launch.json");

        self.tasks = std::fs::read_to_string(&tasks_path)
            .map(|content| parse_tasks_json(&content))
            .unwrap_or_default();
        self.tasks_are_generated = self.tasks.is_empty();
        for mut task in Self::discovered_default_tasks(workspace_root) {
            if !self
                .tasks
                .iter()
                .any(|existing| existing.label == task.label)
            {
                task.is_default &= self.tasks_are_generated;
                self.tasks.push(task);
            }
        }
        self.tasks_are_generated &= !self.tasks.is_empty();

        if launch_path.exists() {
            self.launch_configs_are_generated = false;
            if let Ok(content) = std::fs::read_to_string(&launch_path) {
                self.launch_configs = parse_launch_json(&content);
            }
        } else {
            self.launch_configs = Self::discovered_default_launch_configs(workspace_root);
            self.launch_configs_are_generated = !self.launch_configs.is_empty();
        }

        if self.selected_launch_index >= self.launch_configs.len() {
            self.selected_launch_index = 0;
        }
    }

    pub fn selected_launch_config(&self) -> Option<&VsCodeLaunchConfig> {
        self.launch_configs.get(self.selected_launch_index)
    }

    pub fn discovered_default_tasks(root: &Path) -> Vec<VsCodeTask> {
        crate::domain::project_tasks::discovered_tasks(root)
    }

    pub fn default_task(&self) -> Option<&VsCodeTask> {
        self.tasks
            .iter()
            .find(|task| task.is_default)
            .or_else(|| self.tasks.first())
    }

    pub fn discovered_default_launch_configs(root: &Path) -> Vec<VsCodeLaunchConfig> {
        if crate::domain::project_tasks::is_vscodium(root) {
            vec![VsCodeLaunchConfig {
                name: "Cargo Run (generated)".to_string(),
                config_type: Some("lldb".to_string()),
                request: Some("launch".to_string()),
                program: Some("${workspaceFolder}/target/debug/vscodium-rust".to_string()),
                args: Vec::new(),
                cwd: Some("${workspaceFolder}/src-native".to_string()),
                pre_launch_task: Some("cargo check (vscodium-rust)".to_string()),
                adapter_path: None,
            }]
        } else {
            Vec::new()
        }
    }

    pub fn write_sample_tasks_json(workspace_root: &Path) -> Result<PathBuf, String> {
        let tasks = Self::discovered_default_tasks(workspace_root);
        if tasks.is_empty() {
            return Err("No Cargo tasks were found in this workspace".into());
        }
        let vscode_dir = workspace_root.join(".vscode");
        std::fs::create_dir_all(&vscode_dir).map_err(|error| error.to_string())?;
        let tasks_file = vscode_dir.join("tasks.json");
        let tasks: Vec<_> = tasks
            .into_iter()
            .map(|task| {
                let mut entry = serde_json::json!({
                    "label": task.label,
                    "type": task.task_type,
                    "command": task.command,
                    "args": task.args,
                    "options": {"cwd": task.cwd},
                });
                if let Some(group) = task.group {
                    entry["group"] = if task.is_default {
                        serde_json::json!({"kind": group, "isDefault": true})
                    } else {
                        serde_json::json!(group)
                    };
                }
                entry
            })
            .collect();
        let content = serde_json::to_vec_pretty(&serde_json::json!({
            "version": "2.0.0",
            "tasks": tasks,
        }))
        .map_err(|error| error.to_string())?;
        let mut file = std::fs::File::create_new(&tasks_file).map_err(|error| error.to_string())?;
        std::io::Write::write_all(&mut file, &content).map_err(|error| error.to_string())?;
        Ok(tasks_file)
    }

    pub fn write_sample_launch_json(workspace_root: &Path) -> Result<PathBuf, String> {
        let vscode_dir = workspace_root.join(".vscode");
        std::fs::create_dir_all(&vscode_dir).map_err(|e| e.to_string())?;
        let launch_file = vscode_dir.join("launch.json");
        let content = serde_json::to_vec_pretty(&serde_json::json!({
            "version": "0.2.0",
            "configurations": Self::discovered_default_launch_configs(workspace_root),
        }))
        .map_err(|error| error.to_string())?;
        let mut file = std::fs::File::create_new(&launch_file).map_err(|error| error.to_string())?;
        std::io::Write::write_all(&mut file, &content).map_err(|error| error.to_string())?;
        Ok(launch_file)
    }
}

/// Render the Tasks and Run Configurations UI section (integrated into Run & Debug).
pub fn render_run_configs_section(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let run_configs = &state.run_configs;

    div()
        .flex()
        .flex_col()
        .w_full()
        // ── Top Title Bar: RUN & DEBUG + Reload ──
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(icon_14(IconName::Bug, theme.accent))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("RUN & DEBUG"),
                        ),
                )
                .child(
                    div()
                        .cursor_pointer()
                        .p_1()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                let root = this.state.workspace.root.clone();
                                this.state.run_configs.reload(&root);
                                this.state
                                    .toast_manager
                                    .push_info("Reloaded tasks.json & launch.json");
                                cx.notify();
                            }),
                        )
                        .child(icon_12(IconName::RefreshCw, theme.text_muted)),
                ),
        )
        // ── Last Status Banner (if an action was executed) ──
        .children(run_configs.last_status.as_ref().map(|(name, ok, msg)| {
            let ok_val = *ok;
            div()
                .mx_2()
                .my_1p5()
                .p_1p5()
                .rounded(px(4.0))
                .bg(if ok_val {
                    theme.status_green.opacity(0.12)
                } else {
                    theme.status_red.opacity(0.12)
                })
                .border_1()
                .border_color(if ok_val {
                    theme.status_green.opacity(0.35)
                } else {
                    theme.status_red.opacity(0.35)
                })
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if ok_val {
                            theme.status_green
                        } else {
                            theme.status_red
                        })
                        .child(name.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(msg.clone()),
                )
        }))
        // ── Section 1: Tasks ──
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_1()
                        .bg(theme.bg_raised)
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.state.run_configs.is_tasks_collapsed =
                                    !this.state.run_configs.is_tasks_collapsed;
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .child(icon_12(
                                    if run_configs.is_tasks_collapsed {
                                        IconName::ChevronRight
                                    } else {
                                        IconName::ChevronDown
                                    },
                                    theme.text_muted,
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_muted)
                                        .child("TASKS"),
                                ),
                        ),
                )
                .children((!run_configs.is_tasks_collapsed).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .children(run_configs.tasks_are_generated.then(|| {
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(
                                    "Generated from the detected Cargo workspace. No .vscode/tasks.json found.",
                                )
                                .into_any_element()
                        }))
                        .children(
                        if run_configs.tasks.is_empty() {
                            vec![div()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .p_2()
                                .rounded(px(4.0))
                                .bg(theme.bg_card)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("No .vscode/tasks.json in this workspace. Add one with a tasks array of label/command entries."),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .py_1()
                                        .px_2()
                                        .rounded(px(3.0))
                                        .bg(theme.accent)
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.9))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _event, _window, cx| {
                                                let root = this.state.workspace.root.clone();
                                                match RunConfigsState::write_sample_tasks_json(&root) {
                                                    Ok(_) => {
                                                        this.state.run_configs.reload(&root);
                                                        this.state.toast_manager.push_success(
                                                            "Created .vscode/tasks.json",
                                                        );
                                                    }
                                                    Err(e) => this
                                                        .state
                                                        .toast_manager
                                                        .push_error(&format!("Failed: {e}")),
                                                }
                                                cx.notify();
                                            }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child("Add tasks.json"),
                                        ),
                                )
                                .into_any_element()]
                        } else {
                            run_configs
                                .tasks
                                .iter()
                                .map(|task| {
                                    let task_clone = task.clone();
                                    let task_label = task.label.clone();
                                    let cmd_preview = format!(
                                        "{} {}",
                                        task.command.as_deref().unwrap_or(""),
                                        task.args.join(" ")
                                    );

                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .p_1p5()
                                        .rounded(px(4.0))
                                        .bg(theme.bg_card)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _event, _window, cx| {
                                                this.run_workspace_task(&task_clone);
                                                cx.notify();
                                            }),
                                        )
                                        .child(icon_12(IconName::Play, theme.status_green))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .flex_1()
                                                .gap_0p5()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(theme.text_primary)
                                                        .child(task_label),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family("Consolas")
                                                        .text_color(theme.text_muted)
                                                        .child(cmd_preview),
                                                ),
                                        )
                                        .into_any_element()
                                })
                                .collect()
                        },
                    )
                })),
        )
        // ── Section 2: Launch Configurations ──
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_1()
                        .bg(theme.bg_raised)
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.state.run_configs.is_launch_collapsed =
                                    !this.state.run_configs.is_launch_collapsed;
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .child(icon_12(
                                    if run_configs.is_launch_collapsed {
                                        IconName::ChevronRight
                                    } else {
                                        IconName::ChevronDown
                                    },
                                    theme.text_muted,
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_muted)
                                        .child("LAUNCH CONFIGURATIONS"),
                                ),
                        ),
                )
                .children((!run_configs.is_launch_collapsed).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .children(run_configs.launch_configs_are_generated.then(|| {
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(
                                    "Generated from the detected Cargo workspace. No .vscode/launch.json found.",
                                )
                                .into_any_element()
                        }))
                        .children(
                        if run_configs.launch_configs.is_empty() {
                            vec![div()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .p_2()
                                .rounded(px(4.0))
                                .bg(theme.bg_card)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("No .vscode/launch.json in this workspace. Add one with a configurations array of debugger entries."),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .py_1()
                                        .px_2()
                                        .rounded(px(3.0))
                                        .bg(theme.accent)
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.9))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _event, _window, cx| {
                                                let root = this.state.workspace.root.clone();
                                                match RunConfigsState::write_sample_launch_json(&root) {
                                                    Ok(_) => {
                                                        this.state.run_configs.reload(&root);
                                                        this.state.toast_manager.push_success(
                                                            "Created .vscode/launch.json",
                                                        );
                                                    }
                                                    Err(e) => this
                                                        .state
                                                        .toast_manager
                                                        .push_error(&format!("Failed: {e}")),
                                                }
                                                cx.notify();
                                            }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child("Add launch.json"),
                                        ),
                                )
                                .into_any_element()]
                        } else {
                            run_configs
                                .launch_configs
                                .iter()
                                .enumerate()
                                .map(|(idx, cfg)| {
                                    let desc = format!(
                                        "{} · {} · {}",
                                        cfg.config_type.as_deref().unwrap_or("lldb"),
                                        cfg.request.as_deref().unwrap_or("launch"),
                                        cfg.program.as_deref().unwrap_or("")
                                    );

                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .p_1p5()
                                        .rounded(px(4.0))
                                        .bg(theme.bg_card)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _event, _window, cx| {
                                                this.state.run_configs.selected_launch_index = idx;
                                                this.state.debug_run();
                                                cx.notify();
                                            }),
                                        )
                                        .child(icon_12(IconName::Bug, theme.status_red))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .flex_1()
                                                .gap_0p5()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(theme.text_primary)
                                                        .child(cfg.name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family("Consolas")
                                                        .text_color(theme.text_muted)
                                                        .child(desc),
                                                ),
                                        )
                                        .into_any_element()
                                })
                                .collect()
                        },
                    )
                })),
        )
}
