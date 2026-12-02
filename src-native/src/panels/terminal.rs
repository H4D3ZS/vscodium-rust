use crate::app_state::{FocusedPanel, HadesNativeState};
use crate::ui::icons::{icon_12, icon_14, ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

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
            cx.listener(|this, _event, _window, cx| {
                this.state.layout.focused = FocusedPanel::Terminal;
                cx.notify();
            }),
        )
        // ── Subheader Toolbar / Session Tab Bar ─────────────────────────────
        .child(render_terminal_toolbar(state, theme, is_warp, cx))
        // ── Terminal Body (Warp Blocks or Classic Stream) ────────────────────
        .child(render_terminal_body(state, theme, is_focused, cx))
}

/// Renders the top session tabs, search filter bar, shell picker, and action controls
fn render_terminal_toolbar(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    is_warp: bool,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let is_filtering = state.text_capture == crate::app_state::TextFieldCapture::TerminalFilter;
    let match_count = state.terminal.filter_blocks().len();
    let total_count = state.terminal.blocks.len();

    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .h(px(36.0))
        .px_3()
        .bg(theme.bg_editor)
        .border_b_1()
        .border_color(theme.border_subtle)
        // ── Left: App Icon & Session Tabs ───────────────────────────────────
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .overflow_x_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .pr_1()
                        .child(ui_icon(IconName::Terminal, 14.0, theme.accent))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("TERMINAL"),
                        ),
                )
                // Multi-session tabs
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .children(
                            state
                                .terminal.sessions
                                .iter()
                                .enumerate()
                                .map(|(idx, sess)| {
                                    let is_current = idx == state.terminal.active_idx;
                                    let title = sess.title.clone();
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1p5()
                                        .px_2()
                                        .py_1()
                                        .rounded(px(4.0))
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
                                                this.state.terminal.select(idx);
                                                cx.notify();
                                            }),
                                        )
                                        .on_mouse_down(
                                            MouseButton::Middle,
                                            cx.listener(move |this, _event, _window, cx| {
                                                cx.stop_propagation();
                                                if this.state.terminal.sessions.len() > 1 {
                                                    this.state.terminal.kill_idx(idx);
                                                    cx.notify();
                                                }
                                            }),
                                        )
                                        .child(ui_icon(
                                            IconName::SquareTerminal,
                                            11.0,
                                            if is_current {
                                                theme.accent
                                            } else {
                                                theme.text_muted
                                            },
                                        ))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(if is_current {
                                                    FontWeight::SEMIBOLD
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
                                        // Active status indicator dot
                                        .child(
                                            div().w(px(5.0)).h(px(5.0)).rounded_full().bg(
                                                if is_current {
                                                    theme.status_green
                                                } else {
                                                    theme.text_subtle.opacity(0.4)
                                                },
                                            ),
                                        )
                                        // Close tab button (✕) only when multiple sessions exist
                                        .children((state.terminal.sessions.len() > 1).then(|| {
                                            div()
                                                .p_0p5()
                                                .rounded(px(2.0))
                                                .cursor_pointer()
                                                .hover(|s| s.bg(theme.status_red.opacity(0.2)))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _event, _window, cx| {
                                                        cx.stop_propagation();
                                                        this.state.terminal.kill_idx(idx);
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(icon_12(IconName::X, theme.text_subtle))
                                        }))
                                }),
                        ),
                )
                // Add New Session (+)
                .child(
                    div()
                        .p_1()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.state.spawn_terminal(None);
                                this.state.toast_manager.push_info("Spawned new shell session");
                                cx.notify();
                            }),
                        )
                        .child(icon_12(IconName::Plus, theme.text_muted)),
                ),
        )
        // ── Center: Search & Filter in Command Blocks (only in Blocks mode) ──
        .child(if is_warp {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .px_2()
                .py_0p5()
                .rounded(px(4.0))
                .bg(theme.bg_raised)
                .border_1()
                .border_color(if is_filtering {
                    theme.border_focus
                } else {
                    theme.border_subtle
                })
                .cursor_text()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _event, _window, cx| {
                        this.state.text_capture =
                            crate::app_state::TextFieldCapture::TerminalFilter;
                        cx.notify();
                    }),
                )
                .child(ui_icon(IconName::Search, 11.0, theme.text_muted))
                .child(if state.terminal.filter_query.is_empty() {
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("Filter blocks...")
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child(state.terminal.filter_query.clone()),
                        )
                        .children(is_filtering.then(|| {
                            div().w(px(5.0)).h(px(12.0)).bg(theme.accent)
                        }))
                        .child(
                            div()
                                .px_1()
                                .rounded(px(2.0))
                                .bg(theme.accent.opacity(0.15))
                                .text_xs()
                                .text_color(theme.accent)
                                .child(format!("{match_count}/{total_count}")),
                        )
                        .child(
                            div()
                                .cursor_pointer()
                                .hover(|s| s.text_color(theme.text_primary))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.state.terminal.filter_query.clear();
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::X, theme.text_muted)),
                        )
                        .into_any_element()
                })
                .into_any_element()
        } else {
            div().flex_1().into_any_element()
        })
        // ── Right: Shell Selector, Mode Switcher, Clear, Kill ───────────────
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                // Portable Shell Switcher
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_0p5()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .hover(|s| s.bg(theme.bg_hover))
                        .text_xs()
                        .text_color(theme.text_muted)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                if cfg!(windows) {
                                    if this.state.terminal.preferred_shell == "bash" {
                                        this.state.terminal.preferred_shell = "wsl".to_string();
                                        this.state.toast_manager.push_info("Active shell: WSL2 (Linux Subsystem)");
                                    } else if this.state.terminal.preferred_shell == "wsl" {
                                        this.state.terminal.preferred_shell = "powershell".to_string();
                                        this.state.toast_manager.push_info("Active shell: PowerShell");
                                    } else if this.state.terminal.preferred_shell == "powershell" {
                                        this.state.terminal.preferred_shell = "cmd".to_string();
                                        this.state.toast_manager.push_info("Active shell: Command Prompt (cmd)");
                                    } else {
                                        this.state.terminal.preferred_shell = "bash".to_string();
                                        this.state.toast_manager.push_info("Active shell: Git Bash (POSIX Portable)");
                                    }
                                } else {
                                    if this.state.terminal.preferred_shell == "bash" {
                                        this.state.terminal.preferred_shell = "zsh".to_string();
                                        this.state.toast_manager.push_info("Active shell: Zsh");
                                    } else if this.state.terminal.preferred_shell == "zsh" {
                                        this.state.terminal.preferred_shell = "sh".to_string();
                                        this.state.toast_manager.push_info("Active shell: POSIX sh");
                                    } else {
                                        this.state.terminal.preferred_shell = "bash".to_string();
                                        this.state.toast_manager.push_info("Active shell: Bash");
                                    }
                                }
                                cx.notify();
                            }),
                        )
                        .child(ui_icon(IconName::Terminal, 10.0, theme.accent))
                        .child(match state.terminal.preferred_shell.as_str() {
                            "bash" => "bash",
                            "wsl" => "wsl",
                            "zsh" => "zsh",
                            "sh" => "sh",
                            "powershell" => "pwsh",
                            _ => "cmd",
                        })
                        .child(icon_12(IconName::ChevronDown, theme.text_subtle)),
                )
                // Stream vs Blocks Mode Toggle Pill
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
                                this.state.terminal.warp_mode = !this.state.terminal.warp_mode;
                                this.state.toast_manager.push_info(if this.state.terminal.warp_mode {
                                    "Switched to Blocks Mode"
                                } else {
                                    "Switched to Stream Mode"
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
                                .child(if is_warp { "Blocks" } else { "Stream" }),
                        ),
                )
                // Clear Blocks / Terminal Lines (Trash)
                .child(
                    div()
                        .p_1()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.state.terminal.clear();
                                this.state.terminal.clear_blocks();
                                this.state.terminal.filter_query.clear();
                                this.state.toast_manager.push_info("Cleared terminal output and blocks");
                                cx.notify();
                            }),
                        )
                        .child(icon_14(IconName::Trash, theme.text_subtle)),
                ),
        )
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
            render_classic_stream_container(state, theme, is_focused, cx).into_any_element()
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

/// Authentic Unix Terminal Empty State Welcome Hero
fn render_warp_empty_hero(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let cwd_display = state.term_cwd().display().to_string();
    let quick_commands = state.workspace_quick_commands();

    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .py_6()
        .px_4()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .max_w(px(640.0))
                .w_full()
                .rounded(px(8.0))
                .border_1()
                .border_color(theme.border_subtle)
                .bg(theme.bg_editor)
                .overflow_hidden()
                // Hero Header Banner
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px_4()
                        .py_2p5()
                        .bg(theme.bg_raised)
                        .border_b_1()
                        .border_color(theme.border_subtle)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(ui_icon(IconName::Terminal, 14.0, theme.accent))
                                .child(
                                    div()
                                        .font_family("Cascadia Code, Consolas, monospace")
                                        .font_weight(FontWeight::BOLD)
                                        .text_xs()
                                        .text_color(theme.text_primary)
                                        .child("COMMAND BLOCKS"),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(theme.accent.opacity(0.15))
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.accent)
                                        .child("Interactive Shell"),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child("Workspace Environment"),
                        ),
                )
                // Hero Content
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .p_4()
                        .gap_3()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(
                                    "Commands execute in discrete blocks with exit code badges, real-time duration telemetry, and local AI error diagnosis.",
                                ),
                        )
                        // Working directory hint
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .px_2p5()
                                .py_1p5()
                                .rounded(px(4.0))
                                .bg(theme.bg_hover)
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(ui_icon(IconName::Folder, 11.0, theme.text_muted))
                                .child(format!("CWD: {cwd_display}")),
                        )
                        // Quick Start Command Launchers
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child("Quick Launch Commands:"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .gap_2()
                                        .children(quick_commands.into_iter().map(|cmd| {
                                            let cmd_str = cmd.to_string();
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .px_2p5()
                                                .py_1()
                                                .rounded(px(4.0))
                                                .bg(theme.bg_raised)
                                                .border_1()
                                                .border_color(theme.border_subtle)
                                                .cursor_pointer()
                                                .hover(|s| s.bg(theme.bg_hover).border_color(theme.accent))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _event, _window, cx| {
                                                        this.state.execute_terminal_command(&cmd_str);
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(ui_icon(IconName::ChevronRight, 10.0, theme.accent))
                                                .child(
                                                    div()
                                                        .font_family("Cascadia Code, Consolas, monospace")
                                                        .text_xs()
                                                        .text_color(theme.text_primary)
                                                        .child(cmd),
                                                )
                                        })),
                                ),
                        )
                        // Keyboard shortcut cheatsheet
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .pt_2()
                                .border_t_1()
                                .border_color(theme.border_subtle.opacity(0.6))
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child("⏎ Run  ·  ↑/↓ History  ·  Ctrl+C Kill  ·  Ctrl+L Clear  ·  Ctrl+V Paste"),
                        ),
                ),
        )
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
                                        .font_family("Cascadia Code, Consolas, monospace")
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
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_color(theme.accent)
                                .child(format!("{running_elapsed_secs}s"))
                        }))
                        // Duration Badge
                        .children(block.duration_ms.map(|ms| {
                            div()
                                .text_xs()
                                .font_family("Cascadia Code, Consolas, monospace")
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
        .font_family("Cascadia Code, Consolas, monospace")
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
fn render_classic_stream_container(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    is_focused: bool,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let active_prompt = &state.terminal.active_prompt;

    div()
        .id("terminal_output_scroll")
        .flex()
        .flex_col()
        .flex_1()
        .overflow_y_scroll()
        .bg(rgb(0x0c0d12))
        .px_3()
        .py_2()
        .gap_0p5()
        .font_family("Cascadia Code, Consolas, monospace")
        .text_xs()
        .cursor_text()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _event, _window, cx| {
                this.state.layout.focused = FocusedPanel::Terminal;
                cx.notify();
            }),
        )
        // The live screen, drawn from the emulator's cells.
        //
        // Styles come from the grid rather than from re-parsing escape codes
        // out of the text: the emulator consumes those, so by the time a line
        // reaches here there is nothing left to parse. Runs of identical style
        // are already merged, so this is a handful of elements per row rather
        // than one per cell.
        .children(state.terminal.spans.iter().filter(|row| {
            // Blank rows below the prompt would pad the panel with emptiness.
            !row.is_empty()
        }).map(|row| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .min_h(px(15.0))
                .children(row.iter().map(|run| {
                    let mut el = div().child(run.text.clone());
                    el = el.text_color(
                        vt_color(run.fg).unwrap_or(theme.text_primary),
                    );
                    if run.attrs & ::engine::domain::terminal::vt::Attrs::BOLD != 0 {
                        el = el.font_weight(FontWeight::BOLD);
                    }
                    if run.attrs & ::engine::domain::terminal::vt::Attrs::ITALIC != 0 {
                        el = el.italic();
                    }
                    el
                }))
                .into_any_element()
        }))
        // Anything not from the emulator — block output, injected notices —
        // still carries escape codes, so it keeps the text-parsing path.
        .children(state.terminal.lines.iter().filter(|_| state.terminal.spans.is_empty()).map(|line| {
            let segments = crate::terminal_ansi::parse_ansi_line(line);
            if segments.is_empty() {
                div().h(px(15.0)).into_any_element()
            } else {
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .min_h(px(15.0))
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
        // Active prompt line with cursor block
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .min_h(px(15.0))
                .children(if !active_prompt.is_empty() {
                    let segments = crate::terminal_ansi::parse_ansi_line(active_prompt);
                    segments
                        .into_iter()
                        .map(|seg| {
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
                            el.into_any_element()
                        })
                        .collect::<Vec<_>>()
                } else if state.terminal.lines.is_empty() {
                    vec![div().text_color(theme.text_muted).child("$ ").into_any_element()]
                } else {
                    Vec::new()
                })
                .child(
                    div()
                        .w(px(7.0))
                        .h(px(13.0))
                        .bg(if is_focused {
                            theme.accent
                        } else {
                            theme.text_muted.opacity(0.4)
                        }),
                ),
        )
}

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

    let shell_label = match state.terminal.preferred_shell.to_ascii_lowercase().as_str() {
        "bash" => if cfg!(windows) { "⚡ Git Bash (Portable)" } else { "⚡ Bash" },
        "zsh" => "⚡ Zsh",
        "sh" => "⚡ POSIX sh",
        "pwsh" | "powershell" => "❯ PowerShell 7",
        _ => "⚡ Shell",
    };

    let quick_commands = state.workspace_quick_commands();

    div()
        .flex()
        .flex_col()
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
                        .child("↑/↓ history · Ctrl+C kill · Ctrl+L clear"),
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
                    cx.listener(|this, _event, _window, cx| {
                        this.state.layout.focused = FocusedPanel::Terminal;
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
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_xs()
                                .children(empty.then(|| {
                                    div()
                                        .text_color(theme.text_muted)
                                        .child("Type a command or ask AI... (e.g. cargo check, git status, ls -la)")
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
                                        let cmd = this.state.terminal.input.clone();
                                        this.state.execute_terminal_command(&cmd);
                                        cx.notify();
                                    }),
                                )
                                .child("Run ⏎"),
                        ),
                ),
        )
        // ── Quick Command Pills Strip ───────────────────────────────────────
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .px_3()
                .pb_2()
                .overflow_x_hidden()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("Quick:"),
                )
                .children(quick_commands.into_iter().map(|cmd| {
                    let cmd_str = cmd.to_string();
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(theme.bg_hover)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_raised).border_color(theme.accent))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _event, _window, cx| {
                                this.state.terminal.set_input(cmd_str.clone());
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(cmd),
                        )
                })),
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
