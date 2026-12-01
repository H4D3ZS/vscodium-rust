use crate::app_state::HadesNativeState;
use crate::panels::debug::DebugSessionStatus;
use crate::panels::traits::BottomPanelTab;
use crate::ui::icons::{icon_12, icon_14, IconName};
use crate::HadesAppView;
use core_kit::clip;
use gpui_kit::gpui::*;

/// Caps on the retained console log and input history.
const MAX_ENTRIES: usize = 2000;
const MAX_ENTRY_BYTES: usize = 4 * 1024;
const MAX_INPUT_HISTORY: usize = 200;
/// Newest entries drawn; the list is not virtualized.
const VISIBLE_ENTRIES: usize = 500;

/// The category of a debug console entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleEntryKind {
    Input,
    Output,
    Error,
    Info,
}

/// A line in the debug console evaluation log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugConsoleEntry {
    pub kind: ConsoleEntryKind,
    pub content: String,
}

/// State for the Debug Console REPL panel.
#[derive(Clone, Debug, Default)]
pub struct DebugConsoleState {
    pub entries: Vec<DebugConsoleEntry>,
    pub input: String,
    pub history: Vec<String>,
    pub history_cursor: Option<usize>,
}

impl DebugConsoleState {
    /// Append an entry, clipping its text and evicting the oldest past the cap.
    fn push_entry(&mut self, kind: ConsoleEntryKind, mut content: String) {
        if content.len() > MAX_ENTRY_BYTES {
            content = format!("{}…", clip(&content, MAX_ENTRY_BYTES));
        }
        self.entries.push(DebugConsoleEntry { kind, content });
        let excess = self.entries.len().saturating_sub(MAX_ENTRIES);
        self.entries.drain(..excess);
    }

    pub fn log(&mut self, content: impl Into<String>) {
        self.push_entry(ConsoleEntryKind::Output, content.into());
    }

    pub fn log_err(&mut self, content: impl Into<String>) {
        self.push_entry(ConsoleEntryKind::Error, content.into());
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Show an expression the user sent to a live session.
    pub fn echo(&mut self, expr: &str) {
        self.push_entry(ConsoleEntryKind::Input, expr.trim().to_string());
    }

    pub fn evaluate(&mut self, expr: &str, _session_status: &DebugSessionStatus) {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return;
        }

        // Add to input history
        self.push_entry(ConsoleEntryKind::Input, trimmed.to_string());
        if !self.history.iter().any(|h| h == trimmed) {
            self.history
                .push(clip(trimmed, MAX_ENTRY_BYTES).to_string());
            let excess = self.history.len().saturating_sub(MAX_INPUT_HISTORY);
            self.history.drain(..excess);
        }
        self.history_cursor = None;
        self.input.clear();

        // Built-in expression evaluator. Without an attached debug adapter there
        // is no live frame to inspect, so only self-contained expressions (help,
        // clear, integer arithmetic) are evaluated; anything else is reported
        // honestly rather than fabricating a result.
        let lower = trimmed.to_lowercase();
        let result = if lower == "help" {
            "Available commands: help, clear, <integer arithmetic>".to_string()
        } else if lower == "clear" || lower == "cls" {
            self.entries.clear();
            return;
        } else if let Ok(n) = eval_simple_math(trimmed) {
            format!("{n}")
        } else {
            format!("(no debug adapter attached) cannot evaluate `{trimmed}`")
        };

        self.push_entry(ConsoleEntryKind::Output, result);
    }
}

fn eval_simple_math(expr: &str) -> Result<i64, ()> {
    if let Some((l, r)) = expr.split_once('+') {
        let a = l.trim().parse::<i64>().map_err(|_| ())?;
        let b = r.trim().parse::<i64>().map_err(|_| ())?;
        Ok(a + b)
    } else if let Some((l, r)) = expr.split_once('-') {
        let a = l.trim().parse::<i64>().map_err(|_| ())?;
        let b = r.trim().parse::<i64>().map_err(|_| ())?;
        Ok(a - b)
    } else if let Some((l, r)) = expr.split_once('*') {
        let a = l.trim().parse::<i64>().map_err(|_| ())?;
        let b = r.trim().parse::<i64>().map_err(|_| ())?;
        Ok(a * b)
    } else {
        Err(())
    }
}

pub struct DebugConsolePanel;

impl Default for DebugConsolePanel {
    fn default() -> Self {
        Self
    }
}

impl BottomPanelTab for DebugConsolePanel {
    fn id(&self) -> &'static str {
        "debug_console"
    }

    fn title(&self) -> &'static str {
        "DEBUG CONSOLE"
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        let theme = &state.theme;
        let console_state = &state.debug_console;
        let is_running = state.debug.session_status != DebugSessionStatus::Stopped;

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.bg_editor)
            // Toolbar Header
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .h(px(32.0))
                    .px_3()
                    .bg(theme.bg_titlebar)
                    .border_b_1()
                    .border_color(theme.border_subtle)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(icon_12(
                                IconName::Bug,
                                if is_running {
                                    theme.status_green
                                } else {
                                    theme.text_muted
                                },
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text_primary)
                                    .child(if is_running {
                                        "DEBUG SESSION ACTIVE (EVALUATION READY)"
                                    } else {
                                        "DEBUG SESSION STOPPED"
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            // Clear action
                            .child(
                                div()
                                    .p_1()
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.bg_hover))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _event, _window, cx| {
                                            this.state.debug_console.clear();
                                            this.state
                                                .toast_manager
                                                .push_info("Cleared debug console");
                                            cx.notify();
                                        }),
                                    )
                                    .child(icon_14(IconName::Trash, theme.text_muted)),
                            ),
                    ),
            )
            // Scrollable Output Area
            .child(
                div()
                    .id("debug_console_scroll")
                    .flex()
                    .flex_col()
                    .size_full()
                    .overflow_y_scroll()
                    .p_3()
                    .gap_1()
                    .children(
                        console_state
                            .entries
                            .iter()
                            .skip(console_state.entries.len().saturating_sub(VISIBLE_ENTRIES))
                            .map(|entry| {
                                let text_color = match entry.kind {
                                    ConsoleEntryKind::Input => theme.accent,
                                    ConsoleEntryKind::Output => theme.text_primary,
                                    ConsoleEntryKind::Error => theme.status_red,
                                    ConsoleEntryKind::Info => theme.text_muted,
                                };

                                let prefix = match entry.kind {
                                    ConsoleEntryKind::Input => "> ",
                                    ConsoleEntryKind::Output => "  ",
                                    ConsoleEntryKind::Error => "! ",
                                    ConsoleEntryKind::Info => "ℹ ",
                                };

                                div()
                                    .flex()
                                    .flex_row()
                                    .items_start()
                                    .text_xs()
                                    .font_family("Consolas")
                                    .text_color(text_color)
                                    .child(
                                        div()
                                            .w(px(16.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(if entry.kind == ConsoleEntryKind::Input {
                                                theme.accent
                                            } else {
                                                theme.text_muted
                                            })
                                            .child(prefix),
                                    )
                                    .child(div().flex_1().child(entry.content.clone()))
                            }),
                    ),
            )
            // REPL Prompt Input Row
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .h(px(32.0))
                    .px_3()
                    .bg(theme.bg_titlebar)
                    .border_t_1()
                    .border_color(theme.border_subtle)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(18.0))
                            .child(icon_12(IconName::ChevronRight, theme.accent)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .items_center()
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _event, _window, cx| {
                                    this.state.text_capture =
                                        crate::app_state::TextFieldCapture::DebugConsole;
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("Consolas")
                                    .text_color(if console_state.input.is_empty() {
                                        theme.text_muted
                                    } else {
                                        theme.text_primary
                                    })
                                    .child(if console_state.input.is_empty() {
                                        "Evaluate expression in the paused frame (Enter)"
                                            .to_string()
                                    } else {
                                        console_state.input.clone()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .px_2()
                            .py_1()
                            .rounded(px(3.0))
                            .bg(theme.accent)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.85))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _event, _window, cx| {
                                    this.state.debug_console_submit();
                                    cx.notify();
                                }),
                            )
                            .child(icon_12(IconName::Play, theme.text_primary))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text_primary)
                                    .child("Eval"),
                            ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{DebugConsoleState, MAX_ENTRIES, MAX_ENTRY_BYTES};

    #[test]
    fn console_entries_are_capped_in_count_and_size() {
        let mut console = DebugConsoleState::default();
        for i in 0..MAX_ENTRIES + 10 {
            console.log(format!("line {i}"));
        }
        console.log_err("é".repeat(MAX_ENTRY_BYTES));
        assert_eq!(console.entries.len(), MAX_ENTRIES);
        assert_eq!(console.entries[0].content, "line 11");
        assert!(console.entries.last().unwrap().content.len() <= MAX_ENTRY_BYTES + "…".len());
    }
}
