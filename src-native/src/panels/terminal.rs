use crate::app_state::{FocusedPanel, HadesNativeState};
use crate::ui::icons::{icon_12, icon_14, ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub fn render_terminal_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let is_focused = state.focused_panel == FocusedPanel::Terminal;

    let active_sess_title = state
        .terminal_sessions
        .get(state.active_terminal_idx)
        .map(|s| s.title.clone())
        .unwrap_or_else(|| {
            if cfg!(windows) {
                "1: bash (portable)".to_string()
            } else {
                "1: bash".to_string()
            }
        });

    let cwd_display = state
        .workspace_root
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_else(|| "vscodium-rust".to_string());

    let branch = if state.scm.branch.is_empty() {
        "main".to_string()
    } else {
        state.scm.branch.clone()
    };

    let is_warp = state.terminal_warp_mode;

    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_sidebar)
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _event, _window, cx| {
                this.state.focused_panel = FocusedPanel::Terminal;
                cx.notify();
            }),
        )
        // ── Terminal Subheader Toolbar ──────────────────────────────────────
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px(32.0))
                .px_3()
                .bg(theme.bg_editor)
                .border_b_1()
                .border_color(theme.border_subtle)
                // Left: Active Session & Directory & Mode Toggle
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(ui_icon(IconName::Terminal, 13.0, theme.accent))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child(active_sess_title),
                                )
                                .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(
                                    if state.pty.is_some() || is_warp {
                                        theme.status_green
                                    } else {
                                        theme.text_muted
                                    },
                                )),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_hover)
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(format!("📁 {}", cwd_display)),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.accent.opacity(0.1))
                                .text_xs()
                                .text_color(theme.accent)
                                .child(format!("⎇ {}", branch)),
                        )
                        // Warp Mode / Classic Mode Pill Toggle
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if is_warp {
                                    theme.accent.opacity(0.18)
                                } else {
                                    theme.bg_hover
                                })
                                .border_1()
                                .border_color(if is_warp {
                                    theme.accent
                                } else {
                                    theme.border_subtle
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.state.terminal_warp_mode = !this.state.terminal_warp_mode;
                                        this.state.toast_manager.push_info(if this.state.terminal_warp_mode {
                                            "Switched to Warp Block Mode"
                                        } else {
                                            "Switched to Classic PTY Stream"
                                        });
                                        cx.notify();
                                    }),
                                )
                                .child(ui_icon(
                                    if is_warp { IconName::Sparkles } else { IconName::SquareTerminal },
                                    10.0,
                                    if is_warp { theme.accent } else { theme.text_muted },
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if is_warp { theme.accent } else { theme.text_muted })
                                        .child(if is_warp { "⚡ Warp Blocks" } else { "Classic Stream" }),
                                ),
                        ),
                )
                // Right controls: Sessions, Shell Picker, Clear, Kill
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        // Multi-session tabs
                        .children(
                            state
                                .terminal_sessions
                                .iter()
                                .enumerate()
                                .map(|(idx, sess)| {
                                    let is_current = idx == state.active_terminal_idx;
                                    let title = sess.title.clone();
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .cursor_pointer()
                                        .bg(if is_current {
                                            theme.bg_raised
                                        } else {
                                            theme.bg_titlebar
                                        })
                                        .border_1()
                                        .border_color(if is_current {
                                            theme.accent
                                        } else {
                                            theme.border_subtle
                                        })
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _event, _window, cx| {
                                                this.state.select_terminal(idx);
                                                cx.notify();
                                            }),
                                        )
                                        .child(ui_icon(
                                            IconName::Terminal,
                                            10.0,
                                            if is_current {
                                                theme.status_green
                                            } else {
                                                theme.text_muted
                                            },
                                        ))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(if is_current {
                                                    FontWeight::MEDIUM
                                                } else {
                                                    FontWeight::NORMAL
                                                })
                                                .text_color(if is_current {
                                                    theme.text_primary
                                                } else {
                                                    theme.text_muted
                                                })
                                                .child(title),
                                        )
                                }),
                        )
                        // Add New Session (+)
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.state.spawn_terminal(None);
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::Plus, theme.text_subtle)),
                        )
                        // Portable Shell Picker / Switcher
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(theme.bg_raised)
                                .hover(|s| s.bg(theme.bg_hover))
                                .text_xs()
                                .text_color(theme.text_muted)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        // Cycle between Portable Git Bash and PowerShell
                                        if this.state.terminal_preferred_shell == "bash" {
                                            this.state.terminal_preferred_shell = "powershell".to_string();
                                            this.state.toast_manager.push_info("Active shell: PowerShell");
                                        } else if this.state.terminal_preferred_shell == "powershell" {
                                            this.state.terminal_preferred_shell = "cmd".to_string();
                                            this.state.toast_manager.push_info("Active shell: Command Prompt (cmd)");
                                        } else {
                                            this.state.terminal_preferred_shell = "bash".to_string();
                                            this.state.toast_manager.push_info("Active shell: Git Bash (Portable)");
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child(ui_icon(IconName::Terminal, 10.0, theme.accent))
                                .child(match state.terminal_preferred_shell.as_str() {
                                    "bash" => "⚡ Git Bash",
                                    "powershell" => "❯ pwsh",
                                    _ => "cmd",
                                })
                                .child(icon_12(IconName::ChevronDown, theme.text_subtle)),
                        )
                        // Clear Blocks / Terminal
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.state.clear_terminal();
                                        this.state.terminal_blocks.clear();
                                        cx.notify();
                                    }),
                                )
                                .child(icon_14(IconName::Trash, theme.text_subtle)),
                        )
                        // Kill Session Action
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.state.kill_active_terminal();
                                        cx.notify();
                                    }),
                                )
                                .child(icon_14(IconName::X, theme.text_subtle)),
                        ),
                ),
        )
        // Terminal Content (Warp blocks or classic stream + modern prompt)
        .child(render_terminal_body(state, theme, is_focused, cx))
}

fn render_terminal_body(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    is_focused: bool,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .overflow_hidden()
        .child(if state.terminal_warp_mode {
            render_warp_blocks_container(state, theme, cx).into_any_element()
        } else {
            render_classic_stream_container(state, theme, cx).into_any_element()
        })
        .child(render_warp_prompt_dock(state, theme, is_focused, cx))
}

/// Renders the collection of isolated Warp Command Blocks
fn render_warp_blocks_container(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .id("warp_blocks_scroll")
        .flex()
        .flex_col()
        .flex_1()
        .overflow_y_scroll()
        .p_3()
        .gap_3()
        .children(state.terminal_blocks.iter().map(|block| {
            render_warp_block(block, theme, cx)
        }))
}

/// Renders a single Warp Command Block
fn render_warp_block(
    block: &crate::domain::terminal::TerminalBlock,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let block_id_for_collapse = block.id.clone();
    let block_id_for_remove = block.id.clone();
    let cmd_for_copy = block.command.clone();
    let output_for_copy = block.lines.join("\n");
    let cmd_for_ai = block.command.clone();
    let output_for_ai = block.lines.join("\n");
    let exit_code = block.exit_code;
    let is_running = block.is_running;
    let is_collapsed = block.collapsed;

    let dir_name = block
        .cwd
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_else(|| "workspace".to_string());

    let branch_str = block.branch.clone().unwrap_or_else(|| "main".to_string());

    div()
        .flex()
        .flex_col()
        .rounded(px(6.0))
        .border_1()
        .border_color(theme.border_subtle)
        .bg(theme.bg_editor)
        .overflow_hidden()
        // Block Header Card
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px_3()
                .py_1p5()
                .bg(theme.bg_raised)
                .border_b_1()
                .border_color(theme.border_subtle)
                // Left: Status Badge, Command Text, Path Chip
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        // Status Badge
                        .child(if is_running {
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.accent.opacity(0.15))
                                .text_color(theme.accent)
                                .text_xs()
                                .child("● RUNNING")
                        } else if exit_code == Some(0) {
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.status_green.opacity(0.15))
                                .text_color(theme.status_green)
                                .text_xs()
                                .child(ui_icon(IconName::Check, 10.0, theme.status_green))
                                .child("0")
                        } else {
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.status_red.opacity(0.15))
                                .text_color(theme.status_red)
                                .text_xs()
                                .child(ui_icon(IconName::X, 10.0, theme.status_red))
                                .child(format!("{}", exit_code.unwrap_or(1)))
                        })
                        // Command Monospace
                        .child(
                            div()
                                .font_family("Cascadia Code, Consolas, monospace")
                                .font_weight(FontWeight::BOLD)
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child(block.command.clone()),
                        )
                        // Directory Chip
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_hover)
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(dir_name),
                        )
                        // Git Branch Chip
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.accent.opacity(0.1))
                                .text_xs()
                                .text_color(theme.accent)
                                .child(format!("⎇ {}", branch_str)),
                        ),
                )
                // Right: Duration, Timestamp, Quick Action Buttons
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        // Duration Badge
                        .children(block.duration_ms.map(|ms| {
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(if ms < 1000 {
                                    format!("{ms}ms")
                                } else {
                                    format!("{:.2}s", ms as f32 / 1000.0)
                                })
                        }))
                        // Timestamp
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(block.timestamp.clone()),
                        )
                        // AI Explain / Fix Action Button
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_0p5()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(theme.accent.opacity(0.12))
                                .border_1()
                                .border_color(theme.accent.opacity(0.3))
                                .hover(|s| s.bg(theme.accent.opacity(0.25)))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _event, _window, cx| {
                                        let prompt = if exit_code == Some(0) {
                                            format!(
                                                "Explain this terminal command and its output:\n\nCommand: `{}`\nOutput:\n```\n{}\n```",
                                                cmd_for_ai, output_for_ai
                                            )
                                        } else {
                                            format!(
                                                "Diagnose and fix this terminal command failure:\n\nCommand: `{}`\nExit Code: {}\nOutput:\n```\n{}\n```",
                                                cmd_for_ai, exit_code.unwrap_or(1), output_for_ai
                                            )
                                        };
                                        this.state.send_ai_prompt(&prompt);
                                        this.state.active_right_tab = crate::domain::layout::RightSidebarTab::AgentChat;
                                        this.state.right_sidebar_open = true;
                                        this.state.toast_manager.push_info("Sent to AI Assistant");
                                        cx.notify();
                                    }),
                                )
                                .child(ui_icon(IconName::Sparkles, 11.0, theme.accent))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.accent)
                                        .child(if exit_code == Some(0) { "AI Explain" } else { "AI Fix" }),
                                ),
                        )
                        // Copy Command Action
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _event, _window, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(cmd_for_copy.clone()));
                                        this.state.toast_manager.push_info("Copied command to clipboard");
                                        cx.notify();
                                    }),
                                )
                                .child(ui_icon(IconName::Copy, 11.0, theme.text_muted)),
                        )
                        // Copy Output Action
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _event, _window, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(output_for_copy.clone()));
                                        this.state.toast_manager.push_info("Copied output to clipboard");
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::FileText, theme.text_muted)),
                        )
                        // Collapse / Expand Toggle
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _event, _window, cx| {
                                        this.state.toggle_terminal_block_collapse(&block_id_for_collapse);
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(
                                    if is_collapsed { IconName::ChevronRight } else { IconName::ChevronDown },
                                    theme.text_muted,
                                )),
                        )
                        // Delete / Remove Block
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _event, _window, cx| {
                                        this.state.remove_terminal_block(&block_id_for_remove);
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::X, theme.text_muted)),
                        ),
                ),
        )
        // Block Output Body (when not collapsed)
        .children((!is_collapsed).then(|| {
            div()
                .flex()
                .flex_col()
                .px_3()
                .py_2()
                .gap_0p5()
                .font_family("Cascadia Code, Consolas, monospace")
                .text_xs()
                .cursor_text()
                .children(if block.lines.is_empty() {
                    if is_running {
                        vec![div().text_color(theme.text_muted).italic().child("Executing process...").into_any_element()]
                    } else {
                        vec![div().text_color(theme.text_muted).italic().child("[Process completed with 0 output]").into_any_element()]
                    }
                } else {
                    block.lines.iter().map(|line| {
                        let segments = crate::terminal_ansi::parse_ansi_line(line);
                        if segments.is_empty() {
                            div().h(px(14.0)).into_any_element()
                        } else {
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .children(segments.into_iter().map(|seg| {
                                    let mut el = div().child(seg.text);
                                    if let Some(fg) = seg.style.fg {
                                        el = el.text_color(fg);
                                    } else {
                                        el = el.text_color(theme.text_primary);
                                    }
                                    if let Some(bg) = seg.style.bg {
                                        el = el.bg(bg);
                                    }
                                    if seg.style.bold {
                                        el = el.font_weight(FontWeight::BOLD);
                                    }
                                    el
                                }))
                                .into_any_element()
                        }
                    }).collect::<Vec<_>>()
                })
        }))
}

/// Renders the Classic Continuous PTY Stream
fn render_classic_stream_container(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    _cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .id("terminal_output_scroll")
        .flex()
        .flex_col()
        .flex_1()
        .overflow_y_scroll()
        .p_3()
        .gap_0p5()
        .font_family("Cascadia Code, Consolas, monospace")
        .text_xs()
        .cursor_text()
        .children(state.terminal_lines.iter().map(|line| {
            let segments = crate::terminal_ansi::parse_ansi_line(line);
            if segments.is_empty() {
                div().h(px(14.0)).into_any_element()
            } else {
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .children(segments.into_iter().map(|seg| {
                        let mut el = div().child(seg.text);
                        if let Some(fg) = seg.style.fg {
                            el = el.text_color(fg);
                        } else {
                            el = el.text_color(theme.text_primary);
                        }
                        if let Some(bg) = seg.style.bg {
                            el = el.bg(bg);
                        }
                        if seg.style.bold {
                            el = el.font_weight(FontWeight::BOLD);
                        }
                        el
                    }))
                    .into_any_element()
            }
        }))
}

/// Renders the Modern Warp Bottom Docked Prompt
fn render_warp_prompt_dock(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    is_focused: bool,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let branch = if state.scm.branch.is_empty() {
        "main".to_string()
    } else {
        state.scm.branch.clone()
    };

    let shell_label = match state.terminal_preferred_shell.as_str() {
        "bash" => "⚡ Git Bash (Portable)",
        "powershell" => "❯ PowerShell 7",
        _ => "cmd.exe",
    };

    div()
        .flex()
        .flex_col()
        .bg(theme.bg_sidebar)
        .border_t_1()
        .border_color(theme.border_subtle)
        // Top Ribbon of Prompt: Context & Branch & Status
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px(24.0))
                .px_3()
                .bg(theme.bg_raised.opacity(0.6))
                .border_b_1()
                .border_color(theme.border_subtle.opacity(0.4))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.accent.opacity(0.12))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.accent.opacity(0.25)))
                                .text_xs()
                                .text_color(theme.accent)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        if this.state.terminal_preferred_shell == "bash" {
                                            this.state.terminal_preferred_shell = "powershell".to_string();
                                        } else {
                                            this.state.terminal_preferred_shell = "bash".to_string();
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child(shell_label),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(state.workspace_root.display().to_string()),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_hover)
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(format!("⎇ {}", branch)),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child("↑/↓ history · Ctrl+L clear"),
                ),
        )
        // Interactive Command Input Row
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px(34.0))
                .px_3()
                .cursor_text()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _event, _window, cx| {
                        this.state.focused_panel = FocusedPanel::Terminal;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .flex_1()
                        .gap_2()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.accent)
                                .child("❯"),
                        )
                        .child(if state.terminal_input.is_empty() {
                            div()
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child("Type a shell command (e.g. cargo check, git status, ls)...")
                                .into_any_element()
                        } else {
                            div()
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child(state.terminal_input.clone())
                                .into_any_element()
                        })
                        .children(is_focused.then(|| {
                            div().w(px(7.0)).h(px(14.0)).bg(theme.accent)
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        // Natural Language AI Command Generator
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(theme.bg_raised)
                                .hover(|s| s.bg(theme.bg_hover))
                                .border_1()
                                .border_color(theme.border_subtle)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.state.terminal_input = "git status".to_string();
                                        this.state.toast_manager.push_info("Loaded smart suggestion: git status");
                                        cx.notify();
                                    }),
                                )
                                .child(ui_icon(IconName::Sparkles, 11.0, theme.accent))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("AI Assist"),
                                ),
                        )
                        // Run Button
                        .child(
                            div()
                                .px_2p5()
                                .py_1()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(theme.accent)
                                .text_color(theme.text_on_accent)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .hover(|s| s.opacity(0.9))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        let cmd = this.state.terminal_input.clone();
                                        this.state.execute_terminal_command(&cmd);
                                        cx.notify();
                                    }),
                                )
                                .child("Run ⏎"),
                        ),
                ),
        )
}

pub struct TerminalPanel;

impl crate::panels::traits::BottomPanelTab for TerminalPanel {
    fn id(&self) -> &'static str {
        "terminal"
    }

    fn title(&self) -> &'static str {
        "TERMINAL"
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_terminal_panel(state, cx).into_any_element()
    }
}

impl crate::panels::traits::WorkbenchPanel for TerminalPanel {
    fn id(&self) -> &'static str {
        "workbench.view.terminal"
    }

    fn title(&self) -> &'static str {
        "TERMINAL"
    }

    fn icon(&self) -> IconName {
        IconName::SquareTerminal
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_terminal_panel(state, cx).into_any_element()
    }
}
