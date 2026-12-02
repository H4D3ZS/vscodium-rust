use crate::app_state::{FocusedPanel, HadesNativeState};
use crate::ui::icons::{icon_12, ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

mod launcher;
mod screen;
mod toolbar;
pub(crate) use screen::TerminalScreenView;

pub fn render_terminal_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let is_focused = state.layout.focused == FocusedPanel::Terminal;
    let is_warp = state.terminal.warp_mode;

    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_sidebar)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _event, window, cx| {
                this.focus_terminal(window, cx);
                cx.notify();
            }),
        )
        // ── Subheader Toolbar / Session Tab Bar ─────────────────────────────
        .child(toolbar::render(state, cx))
        .children(toolbar::shell_choices(state, cx))
        .children(launcher::shelf(state, cx))
        // ── Terminal Body (Warp Blocks or Classic Stream) ────────────────────
        .child(render_terminal_body(state, theme, is_focused, cx))
        .children((!is_warp).then(|| launcher::status(state)))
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
        .child(if state.terminal.warp_mode {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .overflow_hidden()
                .child(render_warp_blocks_container(state, theme, cx))
                .child(render_warp_prompt_dock(state, theme, is_focused, cx))
                .into_any_element()
        } else {
            screen::render(state, cx)
        })
}

/// Most output lines drawn for one block.
const BLOCK_VISIBLE_LINES: usize = 500;
/// Output lines drawn per frame across all blocks, newest first.
const FRAME_VISIBLE_LINES: usize = 1500;
/// Every expanded block still shows this many once the budget is spent.
const MIN_VISIBLE_LINES: usize = 10;

/// How many trailing lines each block may draw. Layout cost grows with every
/// line, and the list is not virtualized because wrapped lines vary in height.
fn line_budgets(blocks: &[&crate::domain::terminal::TerminalBlock]) -> Vec<usize> {
    let mut remaining = FRAME_VISIBLE_LINES;
    let mut budgets: Vec<usize> = blocks
        .iter()
        .rev()
        .map(|block| {
            let wanted = if block.collapsed { 0 } else { block.lines.len() };
            let granted = wanted
                .min(BLOCK_VISIBLE_LINES)
                .min(remaining.max(MIN_VISIBLE_LINES));
            remaining = remaining.saturating_sub(granted);
            granted
        })
        .collect();
    budgets.reverse();
    budgets
}

/// Renders the collection of isolated Warp Command Blocks or the Unix Welcome Hero
fn render_warp_blocks_container(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let filtered_blocks = state.terminal.filter_blocks();

    div()
        .id("warp_blocks_scroll")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_3()
        .gap_3()
        .children(if state.terminal.blocks.is_empty() {
            vec![render_warp_empty_hero(state, theme, cx).into_any_element()]
        } else if filtered_blocks.is_empty() {
            vec![render_warp_filter_empty(state, theme, cx).into_any_element()]
        } else {
            let budgets = line_budgets(&filtered_blocks);
            filtered_blocks
                .into_iter()
                .zip(budgets)
                .map(|(block, lines)| render_warp_block(block, lines, theme, cx).into_any_element())
                .collect()
        })
}

/// Entry point for a fresh command-block session.
fn render_warp_empty_hero(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let cwd = state.term_cwd();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .px_3()
        .py_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .text_color(theme.text_primary)
                .child(ui_icon(IconName::Terminal, 14.0, theme.accent))
                .child("Command blocks")
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .truncate()
                        .child(cwd.display().to_string()),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child("Enter a command below or open an agent session."),
        )
        .child(div().flex().flex_wrap().gap_2().children(
            state.workspace_quick_commands().into_iter().map(|command| {
                div()
                    .id(command)
                    .font_family(crate::ui::fonts::TERMINAL_FAMILY)
                    .text_xs()
                    .text_color(theme.text_primary)
                    .px_2()
                    .py_1()
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(theme.border_subtle)
                    .cursor_pointer()
                    .hover(|button| button.bg(theme.bg_hover))
                    .child(command)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.state.terminal.set_input(command.to_string());
                            cx.notify();
                        }),
                    )
            }),
        ))
}

/// Fallback state when block search filter returns no matches
fn render_warp_filter_empty(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let query = state.terminal.filter_query.clone();

    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .py_12()
        .gap_3()
        .child(ui_icon(IconName::Search, 22.0, theme.text_muted))
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(format!("No command blocks matched filter: \"{query}\"")),
        )
        .child(
            div()
                .px_3()
                .py_1()
                .rounded(px(4.0))
                .bg(theme.bg_raised)
                .border_1()
                .border_color(theme.border_subtle)
                .cursor_pointer()
                .hover(|s| s.bg(theme.bg_hover))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _event, _window, cx| {
                        this.state.terminal.filter_query.clear();
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.accent)
                        .child("Clear Filter"),
                ),
        )
}

/// Renders a single Warp Command Block
fn render_warp_block(
    block: &crate::domain::terminal::TerminalBlock,
    visible_lines: usize,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let block_id_for_collapse = block.id.clone();
    let block_id_for_collapse2 = block.id.clone();
    let block_id_for_remove = block.id.clone();
    let block_id_for_stop = block.id.clone();
    // Seconds elapsed since the command started, for the live running timer.
    // Derived from the HH:MM:SS start stamp (no per-block Instant is stored).
    let running_elapsed_secs: i64 = if block.is_running {
        fn secs(s: &str) -> i64 {
            let mut p = s.split(':');
            let h: i64 = p.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            let m: i64 = p.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            let sec: i64 = p.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            h * 3600 + m * 60 + sec
        }
        let now = chrono::Local::now().format("%H:%M:%S").to_string();
        (secs(&now) - secs(&block.timestamp)).max(0)
    } else {
        0
    };
    let cmd_for_copy = block.command.clone();
    // Output is joined inside the click handlers, not on every frame.
    let block_id_for_copy = block.id.clone();
    let cmd_for_ai = block.command.clone();
    let block_id_for_ai = block.id.clone();
    let exit_code = block.exit_code;
    let is_running = block.is_running;
    let is_collapsed = block.collapsed;
    let line_count = block.lines.len();

    let dir_name = block
        .cwd
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_else(|| "workspace".to_string());

    let branch_str = block.branch.clone().unwrap_or_default();

    div()
        .flex()
        .flex_col()
        .rounded(px(6.0))
        .border_1()
        .border_color(theme.border_subtle)
        .bg(theme.bg_editor)
        .overflow_hidden()
        // ── Block Header Card ───────────────────────────────────────────────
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
                // Left: Status Badge, Command Text, Path Chip, Branch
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
                                .bg(theme.accent.opacity(0.18))
                                .border_1()
                                .border_color(theme.accent.opacity(0.35))
                                .text_color(theme.accent)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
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
                                .border_1()
                                .border_color(theme.status_green.opacity(0.3))
                                .text_color(theme.status_green)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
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
                                .border_1()
                                .border_color(theme.status_red.opacity(0.3))
                                .text_color(theme.status_red)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(ui_icon(IconName::X, 10.0, theme.status_red))
                                .child(format!("{}", exit_code.unwrap_or(1)))
                        })
                        // Command Monospace
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .text_color(theme.accent)
                                        .font_weight(FontWeight::BOLD)
                                        .child("❯"),
                                )
                                .child(
                                    div()
                                        .font_family(crate::ui::fonts::TERMINAL_FAMILY)
                                        .font_weight(FontWeight::BOLD)
                                        .text_xs()
                                        .text_color(theme.text_primary)
                                        .child(block.command.clone()),
                                ),
                        )
                        // Directory Chip
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_hover)
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(ui_icon(IconName::Folder, 10.0, theme.text_muted))
                                .child(dir_name),
                        )
                        // Git Branch Chip
                        .children((!branch_str.is_empty()).then(|| {
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.accent.opacity(0.12))
                                .text_xs()
                                .text_color(theme.accent)
                                .child(format!("⎇ {}", branch_str))
                        })),
                )
                // Right: Duration, Timestamp, AI Button, Actions
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        // Live elapsed timer while running
                        .children(is_running.then(|| {
                            div()
                                .text_xs()
                                .font_family(crate::ui::fonts::TERMINAL_FAMILY)
                                .text_color(theme.accent)
                                .child(format!("{running_elapsed_secs}s"))
                        }))
                        // Duration Badge
                        .children(block.duration_ms.map(|ms| {
                            div()
                                .text_xs()
                                .font_family(crate::ui::fonts::TERMINAL_FAMILY)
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
                                .bg(if exit_code == Some(0) {
                                    theme.accent.opacity(0.12)
                                } else {
                                    theme.status_red.opacity(0.15)
                                })
                                .border_1()
                                .border_color(if exit_code == Some(0) {
                                    theme.accent.opacity(0.3)
                                } else {
                                    theme.status_red.opacity(0.4)
                                })
                                .hover(|s| s.opacity(0.85))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _event, _window, cx| {
                                        let output_for_ai =
                                            this.state.terminal.block_output(&block_id_for_ai);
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
                                        let sent = this.state.send_ai_prompt(&prompt);
                                        if sent {
                                            this.state.layout.right_tab =
                                                crate::domain::layout::RightSidebarTab::AgentChat;
                                            this.state.layout.right_open = true;
                                            this.state.toast_manager.push_info("Sent to AI Assistant");
                                        } else {
                                            this.state.toast_manager.push_warning(
                                                "Agent is busy: prompt not sent",
                                            );
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child(ui_icon(
                                    IconName::Sparkles,
                                    11.0,
                                    if exit_code == Some(0) {
                                        theme.accent
                                    } else {
                                        theme.status_red
                                    },
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if exit_code == Some(0) {
                                            theme.accent
                                        } else {
                                            theme.status_red
                                        })
                                        .child(match exit_code {
                                            Some(0) => "AI Explain",
                                            Some(_) => "AI Diagnose & Fix",
                                            None => "AI Explain",
                                        }),
                                ),
                        )
                        // Stop (kill) a running command
                        .children(is_running.then(|| {
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_0p5()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(theme.status_red.opacity(0.15))
                                .border_1()
                                .border_color(theme.status_red.opacity(0.4))
                                .hover(|s| s.opacity(0.85))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _event, _window, cx| {
                                        this.state.terminal.kill_running_block(&block_id_for_stop);
                                        this.state.toast_manager.push_info("Stopped command");
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::X, theme.status_red))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.status_red)
                                        .child("Stop"),
                                )
                        }))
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
                                        let output = this.state.terminal.block_output(&block_id_for_copy);
                                        cx.write_to_clipboard(ClipboardItem::new_string(output));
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
                                        this.state.terminal.toggle_block_collapse(&block_id_for_collapse);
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
                                        this.state.terminal.remove_block(&block_id_for_remove);
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::X, theme.text_muted)),
                        ),
                ),
        )
        // ── Block Output Body ───────────────────────────────────────────────
        .child(if is_collapsed {
            div()
                .px_3()
                .py_1p5()
                .bg(theme.bg_editor)
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event, _window, cx| {
                        this.state.terminal.toggle_block_collapse(&block_id_for_collapse2);
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .italic()
                        .child(format!("[Output collapsed · {line_count} lines · click to expand]")),
                )
                .into_any_element()
        } else {
            render_block_output(block, visible_lines, theme).into_any_element()
        })
}

/// A block's output: the newest `visible_lines` lines, or a status note when
/// there is no output at all.
fn render_block_output(
    block: &crate::domain::terminal::TerminalBlock,
    visible_lines: usize,
    theme: &crate::theme::Theme,
) -> impl IntoElement {
    let hidden = block.lines.len().saturating_sub(visible_lines);
    let body = div()
        .flex()
        .flex_col()
        .px_3()
        .py_2()
        .gap_0p5()
        .font_family(crate::ui::fonts::TERMINAL_FAMILY)
        .text_xs()
        .cursor_text();
    if block.lines.is_empty() {
        return body.child(render_block_empty_note(block, theme));
    }
    body.children((hidden > 0).then(|| {
        div()
            .text_color(theme.text_subtle)
            .italic()
            .child(format!("… {hidden} earlier lines not drawn · Copy Output includes them"))
    }))
    .children(
        block.lines[hidden..]
            .iter()
            .map(|line| render_ansi_line(line, theme)),
    )
}

fn render_block_empty_note(
    block: &crate::domain::terminal::TerminalBlock,
    theme: &crate::theme::Theme,
) -> AnyElement {
    if block.is_running {
        return div()
            .flex()
            .items_center()
            .gap_2()
            .text_color(theme.accent)
            .italic()
            .child(ui_icon(IconName::Sparkles, 11.0, theme.accent))
            .child("Running… type to answer prompts · Enter sends · Ctrl+C interrupts · Stop to kill")
            .into_any_element();
    }
    div()
        .text_color(theme.text_subtle)
        .italic()
        .child(format!(
            "[Process completed with exit code {} · No output]",
            block.exit_code.unwrap_or(0)
        ))
        .into_any_element()
}

fn render_ansi_line(line: &str, theme: &crate::theme::Theme) -> AnyElement {
    let segments = crate::terminal_ansi::parse_ansi_line(line);
    if segments.is_empty() {
        return div().h(px(14.0)).into_any_element();
    }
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

/// Renders the Classic Continuous PTY Stream
/// Renders the Modern Warp Elevated Bottom Docked Prompt
fn render_warp_prompt_dock(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    is_focused: bool,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let branch = if state.scm.branch.is_empty() {
        String::new()
    } else {
        state.scm.branch.clone()
    };

    let shell_label = state.terminal.preferred_shell.clone();

    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .bg(theme.bg_sidebar)
        .border_t_1()
        .border_color(theme.border_subtle)
        // ── Top Ribbon of Prompt: Context & Branch & Status ─────────────────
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
                                        if cfg!(windows) {
                                            if this.state.terminal.preferred_shell == "bash" {
                                                this.state.terminal.preferred_shell = "powershell".to_string();
                                            } else {
                                                this.state.terminal.preferred_shell = "bash".to_string();
                                            }
                                        } else {
                                            if this.state.terminal.preferred_shell == "bash" {
                                                this.state.terminal.preferred_shell = "zsh".to_string();
                                            } else {
                                                this.state.terminal.preferred_shell = "bash".to_string();
                                            }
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
                                .child(state.term_cwd().display().to_string()),
                        )
                        .children((!branch.is_empty()).then(|| {
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_hover)
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(format!("⎇ {}", branch))
                        })),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child("↑ ↓ History    Ctrl+C Interrupt"),
                ),
        )
        // ── Main Elevated Input Card ────────────────────────────────────────
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .min_h(px(36.0))
                .m_2()
                .px_3()
                .py_1p5()
                .rounded(px(6.0))
                .bg(theme.bg_raised)
                .border_1()
                .border_color(if is_focused {
                    theme.border_focus
                } else {
                    theme.border_subtle
                })
                .cursor_text()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _event, window, cx| {
                        this.focus_terminal(window, cx);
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
                        .child({
                            // Split the input at the caret so the cursor bar can
                            // be drawn in place (not only at the end). The caret
                            // is kept on a char boundary, but snap defensively.
                            let mut caret =
                                state.terminal.input_caret.min(state.terminal.input.len());
                            while caret > 0 && !state.terminal.input.is_char_boundary(caret) {
                                caret -= 1;
                            }
                            let (pre, post) = state.terminal.input.split_at(caret);
                            let (pre, post) = (pre.to_string(), post.to_string());
                            let empty = state.terminal.input.is_empty();
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .flex_1()
                                .font_family(crate::ui::fonts::TERMINAL_FAMILY)
                                .text_xs()
                                .children(empty.then(|| {
                                    div()
                                        .text_color(theme.text_muted)
                                        .child("Enter a command")
                                }))
                                .children((!pre.is_empty()).then(|| {
                                    div().text_color(theme.text_primary).child(pre)
                                }))
                                .children(is_focused.then(|| {
                                    div().w(px(7.0)).h(px(14.0)).bg(theme.accent)
                                }))
                                .children((!post.is_empty()).then(|| {
                                    div().text_color(theme.text_primary).child(post)
                                }))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        // Workspace-aware command suggestion
                        .child({
                            let has_suggestion = state.suggest_terminal_command().is_some();
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .opacity(if has_suggestion { 1.0 } else { 0.6 })
                                .bg(theme.bg_hover)
                                .hover(|s| s.bg(theme.bg_raised))
                                .border_1()
                                .border_color(theme.border_subtle)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        match this.state.suggest_terminal_command() {
                                            Some(cmd) => {
                                                this.state.terminal.set_input(cmd.clone());
                                                this.state
                                                    .toast_manager
                                                    .push_info(&format!("Suggestion: {cmd}"));
                                            }
                                            None => {
                                                this.state.toast_manager.push_info(
                                                    "No command suggestion for this workspace",
                                                );
                                            }
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child(ui_icon(IconName::Sparkles, 11.0, theme.accent))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("Suggest"),
                                )
                        })
                        // Run Button
                        .child(
                            div()
                                .px_3()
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
                                        this.state.submit_terminal_input();
                                        cx.notify();
                                    }),
                                )
                                .child("Run ⏎"),
                        ),
                ),
        )

}

/// A terminal colour as the renderer needs it.
///
/// `None` means "use the theme's foreground", which is what `Color::Default`
/// is for — hardcoding white there makes a light theme unreadable.
fn vt_color(c: ::engine::domain::terminal::vt::Color) -> Option<Rgba> {
    use ::engine::domain::terminal::vt::Color;
    /// The 16 ANSI colours. Taken from the standard xterm palette so output
    /// matches what the same program prints in any other terminal.
    const ANSI: [u32; 16] = [
        0x000000, 0xcd0000, 0x00cd00, 0xcdcd00, 0x0000ee, 0xcd00cd, 0x00cdcd, 0xe5e5e5,
        0x7f7f7f, 0xff0000, 0x00ff00, 0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff,
    ];
    match c {
        Color::Default => None,
        Color::Indexed(i) => Some(rgb(ANSI[(i as usize) & 15])),
        Color::Palette(i) => Some(rgb(palette_256(i))),
        Color::Rgb(r, g, b) => Some(rgb(
            ((r as u32) << 16) | ((g as u32) << 8) | b as u32,
        )),
    }
}

/// The xterm 256-colour palette: 16 ANSI, a 6x6x6 cube, then 24 greys.
fn palette_256(i: u8) -> u32 {
    const ANSI: [u32; 16] = [
        0x000000, 0xcd0000, 0x00cd00, 0xcdcd00, 0x0000ee, 0xcd00cd, 0x00cdcd, 0xe5e5e5,
        0x7f7f7f, 0xff0000, 0x00ff00, 0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff,
    ];
    match i {
        0..=15 => ANSI[i as usize],
        16..=231 => {
            let n = i as u32 - 16;
            let step = |v: u32| if v == 0 { 0 } else { 55 + v * 40 };
            let r = step(n / 36);
            let g = step((n % 36) / 6);
            let b = step(n % 6);
            (r << 16) | (g << 8) | b
        }
        _ => {
            // The grey ramp, 8..238 in steps of 10.
            let v = 8 + (i as u32 - 232) * 10;
            (v << 16) | (v << 8) | v
        }
    }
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
