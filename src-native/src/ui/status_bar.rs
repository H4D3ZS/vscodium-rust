use crate::app_state::HadesNativeState;
use crate::ui::icons::{icon_12, ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub fn render_status_bar(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;

    let workspace_name = state
        .workspace_root
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "No folder open".to_string());
    let git_branch = if state.scm.branch.is_empty() {
        "No repository".to_string()
    } else {
        state.scm.branch.clone()
    };
    let (chat_tokens, ctx_tokens) = {
        let est: usize = state
            .chat_messages
            .iter()
            .map(|m| m.text.chars().count() / 4 + 1)
            .sum();
        let ctx = state
            .inference_health
            .active_model()
            .map(|m| m.context_length)
            .unwrap_or(0);
        (est, ctx)
    };

    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .h(px(22.0))
        .w_full()
        .bg(theme.bg_status_bar)
        .border_t_1()
        .border_color(theme.border_subtle)
        .px_2()
        .text_xs()
        .text_color(theme.text_muted)
        // Left Section
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                // Remote Indicator Badge (>< icon on green square)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(28.0))
                        .h(px(22.0))
                        .bg(rgb(0x16a34a))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(0x15803d)))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            let cmds = this.commands.clone();
                            this.quick_open.open_commands(&this.state, &cmds);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .child("><")
                        )
                )
                // Workspace Name
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .font_weight(FontWeight::MEDIUM)
                        .child(workspace_name)
                )
                // Git Branch
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            this.state.set_activity(crate::app_state::ActivityTab::SourceControl);
                            this.state.left_sidebar_open = true;
                            cx.notify();
                        }))
                        .child(icon_12(IconName::GitBranch, theme.text_muted))
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .child(git_branch)
                        )
                )
                // Synchronize Changes (sync icon)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, window, cx| {
                            let root = this.state.workspace_root.clone();
                            this.state.scm.is_refreshing = true;
                            this.state.toast_manager.push_info("Git pull: synchronizing with remote...");
                            cx.notify();

                            cx.spawn_in(window, async move |this, cx| {
                                let (banner, refreshed_scm) = cx.background_executor().spawn(async move {
                                    let out = crate::panels::scm::git_cmd(&root)
                                        .args(["pull"])
                                        .output();
                                    let banner = match out {
                                        Ok(o) => {
                                            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                                            if !s.is_empty() {
                                                s
                                            } else {
                                                let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                                                if err.is_empty() {
                                                    "Git pull complete".to_string()
                                                } else {
                                                    err
                                                }
                                            }
                                        }
                                        Err(e) => format!("Git pull failed: {}", e),
                                    };
                                    let mut temp_state = crate::panels::scm::ScmState::default();
                                    temp_state.refresh(&root);
                                    (banner, temp_state)
                                }).await;

                                let _ = this.update_in(cx, |this, _w, cx| {
                                    this.state.scm.branch = refreshed_scm.branch;
                                    this.state.scm.branches = refreshed_scm.branches;
                                    this.state.scm.changes = refreshed_scm.changes;
                                    this.state.scm.commits = refreshed_scm.commits;
                                    this.state.scm.git_graph = refreshed_scm.git_graph;
                                    this.state.scm.status_banner = Some(banner.clone());
                                    this.state.scm.is_refreshing = false;
                                    this.state.toast_manager.push_info(&banner);
                                    cx.notify();
                                });
                            }).detach();
                        }))
                        .child(icon_12(
                            IconName::RefreshCw,
                            if state.scm.is_refreshing { theme.accent } else { theme.text_muted },
                        ))
                )
                // Cursor AI Agent Status Pill
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .cursor_pointer()
                        .px_2()
                        .py_0p5()
                        .rounded(px(4.0))
                        .bg(rgba(0x22c55e14))
                        .border_1()
                        .border_color(rgba(0x22c55e30))
                        .hover(|s| s.bg(rgba(0x22c55e24)))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            this.state.right_sidebar_open = !this.state.right_sidebar_open;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded_full()
                                .bg(if state.is_agent_thinking { rgb(0x38bdf8) } else { rgb(0x22c55e) })
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if state.is_agent_thinking { theme.accent } else { rgb(0x22c55e) })
                                .child(if state.is_agent_thinking { "✦ Agent Thinking..." } else { "✦ AI Agent: Ready" })
                        )
                )
                // Problems / Diagnostics (Clickable: opens bottom panel PROBLEMS tab)
                .child({
                    let err_count = state.active_tab().map(|t| {
                        t.model.diagnostics.iter().filter(|d| matches!(d.severity, crate::editor::engine::decorations::DiagnosticSeverity::Error)).count()
                    }).unwrap_or(0);
                    let warn_count = state.active_tab().map(|t| {
                        t.model.diagnostics.iter().filter(|d| matches!(d.severity, crate::editor::engine::decorations::DiagnosticSeverity::Warning)).count()
                    }).unwrap_or(0);
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            this.state.set_bottom_tab(crate::app_state::BottomPanelTab::Problems);
                            cx.notify();
                        }))
                        .child(ui_icon(IconName::CircleX, 11.0, if err_count > 0 { theme.status_red } else { theme.text_subtle }))
                        .child(div().child(err_count.to_string()))
                        .child(ui_icon(IconName::TriangleAlert, 11.0, if warn_count > 0 { theme.status_yellow } else { theme.text_subtle }))
                        .child(div().child(warn_count.to_string()))
                })
                // LSP Status — real detected servers and live clients, never a
                // fixed "rust-analyzer active" claim.
                .child({
                    let (detected, running) = match state.lsp.lock() {
                        Ok(lsp) => (
                            lsp.detected_servers
                                .iter()
                                .map(|d| d.command.clone())
                                .collect::<Vec<String>>(),
                            lsp.clients.keys().cloned().collect::<Vec<String>>(),
                        ),
                        Err(_) => (Vec::new(), Vec::new()),
                    };
                    let (label, color) = if !running.is_empty() {
                        (format!("LSP: {}", running.join(", ")), theme.status_green)
                    } else if !detected.is_empty() {
                        (
                            format!("LSP: {} detected, not started", detected.join(", ")),
                            theme.status_yellow,
                        )
                    } else {
                        ("LSP: none detected".to_string(), theme.text_subtle)
                    };
                    let label_for_click = label.clone();
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover))
                        .child(ui_icon(IconName::Radio, 10.0, color))
                        .child(div().text_color(color).child(label_for_click))
                })
                // Update available — only after a `/update` check, and only
                // when the feed actually reported something newer. Nothing
                // here phones home on its own: a local-first IDE should not
                // make network calls the user did not ask for.
                .children(state.update_available.clone().map(|latest| {
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(rgba(0x22c55e22))
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                if let Some(url) = this.state.update_url.clone() {
                                    this.state.toast_manager.push_info(&url);
                                }
                                cx.notify();
                            }),
                        )
                        .child(ui_icon(IconName::Download, 10.0, theme.status_green))
                        .child(
                            div()
                                .text_color(theme.status_green)
                                .child(format!("{latest} available")),
                        )
                }))
                // Security / Trust
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            this.state.workspace_trusted = !this.state.workspace_trusted;
                            let msg = if this.state.workspace_trusted {
                                "Workspace set to Trusted"
                            } else {
                                "Workspace set to Restricted Mode"
                            };
                            this.state.toast_manager.push_info(msg);
                            cx.notify();
                        }))
                        .child(ui_icon(
                            IconName::Shield,
                            10.0,
                            if state.workspace_trusted { theme.status_green } else { theme.status_yellow },
                        ))
                        .child(
                            div()
                                .text_color(if state.workspace_trusted { theme.status_green } else { theme.status_yellow })
                                .child(if state.workspace_trusted { "Trusted" } else { "Restricted" })
                        )
                )
                // BugBot
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            this.state.send_ai_prompt("/review the current changes");
                            cx.notify();
                        }))
                        .child(ui_icon(IconName::Bot, 10.0, theme.text_subtle))
                        .child(div().child("BugBot"))
                )
                // Indexed Status
                .child({
                    let chunks = state.kortex_chunks_indexed;
                    let indexing = state.kortex_indexing_status.to_lowercase().contains("indexing");
                    let display = if indexing {
                        "Indexing…".to_string()
                    } else if chunks >= 1000 {
                        format!("Indexed {:.1}k", chunks as f32 / 1000.0)
                    } else {
                        format!("Indexed {chunks}")
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            this.state.active_right_tab =
                                crate::domain::layout::RightSidebarTab::VectorSearch;
                            this.state.right_sidebar_open = true;
                            cx.notify();
                        }))
                        .child(ui_icon(
                            IconName::Folder,
                            10.0,
                            if indexing { rgb(0x00c6ff) } else { rgb(0x4ade80) },
                        ))
                        .child(
                            div()
                                .text_color(if indexing { rgb(0x00c6ff) } else { theme.text_muted })
                                .child(display),
                        )
                })
                // Model Pill: with Sparkles & live connected status dot (toggles Inference Health Dashboard)
                .child({
                    // Show the identifier the backend actually reported, trimmed
                    // for the pill — never renamed into a marketing model name.
                    let raw = state.inference_health.active_model_name();
                    let active_name = if raw.trim().is_empty() {
                        "No model".to_string()
                    } else {
                        let chars: Vec<char> = raw.chars().collect();
                        if chars.len() > 24 {
                            format!("{}…", chars[..22].iter().collect::<String>())
                        } else {
                            raw
                        }
                    };
                    let dot_color = match state.inference_health.status {
                        crate::ui::InferenceStatus::Connected => rgb(0x10b981),
                        crate::ui::InferenceStatus::Checking => rgb(0xf59e0b),
                        crate::ui::InferenceStatus::Disconnected => rgb(0xf43f5e),
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            this.state.toggle_inference_health();
                            cx.notify();
                        }))
                        .child(ui_icon(IconName::Sparkles, 11.0, theme.accent))
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .child(active_name)
                        )
                        .child(
                            div()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded_full()
                                .bg(dot_color)
                        )
                })
        )
        // Right Section
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                // Token Budget progress bar (estimated from real chat + active model context)
                .children((!state.chat_messages.is_empty() && ctx_tokens > 0).then(|| {
                    let ratio = (chat_tokens as f32 / ctx_tokens as f32).clamp(0.0, 1.0);
                    let bar_w = (ratio * 36.0).max(1.0);
                    let bar_color = if ratio > 0.85 {
                        theme.status_red
                    } else if ratio > 0.6 {
                        theme.status_yellow
                    } else {
                        rgb(0x4ade80)
                    };
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(ui_icon(IconName::Code, 10.0, theme.text_muted))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(format!("{chat_tokens}/{}k", ctx_tokens / 1024))
                        )
                        .child(
                            div()
                                .w(px(36.0))
                                .h(px(3.0))
                                .rounded(px(2.0))
                                .bg(rgba(0xffffff26))
                                .child(
                                    div()
                                        .w(px(bar_w))
                                        .h_full()
                                        .rounded(px(2.0))
                                        .bg(bar_color)
                                )
                        )
                }))
                // Line & Column indicator (interactive: click opens Go to Line)
                .child({
                    let (row, col, sel_info) = state.active_tab().map(|t| {
                        let r = t.cursor_row + 1;
                        let c = t.cursor_col + 1;
                        let sec_len = t.model.cursors.secondary.len();
                        let sel = if sec_len > 0 {
                            format!(" ({} carets)", sec_len + 1)
                        } else if !t.model.cursors.primary.is_empty() {
                            " (selected)".to_string()
                        } else {
                            String::new()
                        };
                        (r, c, sel)
                    }).unwrap_or((1, 1, String::new()));

                    div()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            let cmds = this.commands.clone();
                            this.quick_open.open_line(&this.state, &cmds);
                            cx.notify();
                        }))
                        .child(format!("Ln {row}, Col {col}{sel_info}"))
                })
                // Indentation (interactive: click toggles 2 / 4 spaces)
                .child({
                    let tab_size = state.active_tab().map(|t| t.model.tab_size).unwrap_or(4);
                    div()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            if let Some(tab) = this.state.active_tab_mut() {
                                tab.model.tab_size = if tab.model.tab_size == 4 { 2 } else { 4 };
                                let new_size = tab.model.tab_size;
                                this.state.toast_manager.push_info(&format!("Indentation changed to Spaces: {new_size}"));
                            }
                            cx.notify();
                        }))
                        .child(format!("Spaces: {tab_size}"))
                })
                // File Encoding (interactive: click notifies UTF-8)
                .child(
                    div()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            this.state.toast_manager.push_info("File encoding: UTF-8 (Western/Unicode)");
                            cx.notify();
                        }))
                        .child("UTF-8")
                )
                // Line Endings sequence (detected from the active buffer)
                .child({
                    let eol = state
                        .active_tab()
                        .map(|t| {
                            if t.lines.iter().any(|l| l.ends_with('\r')) {
                                "CRLF"
                            } else {
                                "LF"
                            }
                        })
                        .unwrap_or("LF");
                    div()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            let eol = this
                                .state
                                .active_tab()
                                .map(|t| {
                                    if t.lines.iter().any(|l| l.ends_with('\r')) {
                                        "CRLF"
                                    } else {
                                        "LF"
                                    }
                                })
                                .unwrap_or("LF");
                            this.state.toast_manager.push_info(&format!("End of Line Sequence: {eol}"));
                            cx.notify();
                        }))
                        .child(eol)
                })
                .children(crate::panels::visual::status_action(state, cx))
                // Language Mode (interactive: click opens Command Palette / language mode)
                .child({
                    let lang_mode: String = state.active_tab().map(|t| {
                        match t.model.language.as_str() {
                            "rust" => "Rust".to_string(),
                            "typescript" => "TypeScript".to_string(),
                            "javascript" => "JavaScript".to_string(),
                            "python" => "Python".to_string(),
                            "json" => "JSON".to_string(),
                            "toml" => "TOML".to_string(),
                            "markdown" => "Markdown".to_string(),
                            "bash" => "Shell Script".to_string(),
                            "html" => "HTML".to_string(),
                            "css" => "CSS".to_string(),
                            other => other.to_string(),
                        }
                    }).unwrap_or_else(|| "Plain Text".to_string());

                    div()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            let cmds = this.commands.clone();
                            this.quick_open.open_commands(&this.state, &cmds);
                            cx.notify();
                        }))
                        .child(lang_mode)
                })
                // Notifications indicator
                .child(
                    div()
                        .cursor_pointer()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            this.state.toast_manager.push_info("Notifications: No unread notifications");
                            cx.notify();
                        }))
                        .child(ui_icon(IconName::Info, 11.0, theme.text_muted))
                )
        )
}
