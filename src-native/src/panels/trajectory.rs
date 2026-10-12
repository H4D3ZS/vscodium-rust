//! Model trajectory — what the model actually did, step by step.
//!
//! Ported from upstream's `ModelTrajectoryPane`. The chat transcript shows
//! the conversation; this shows the execution: each prompt, the reasoning
//! block, every planner step, every tool call with its arguments and output,
//! and how long each took. Filterable, and with a failures-only switch, because
//! the question being asked of it is almost always "where did this turn go
//! wrong".
//!
//! Row building and filtering are pure functions over the transcript so they
//! are unit-tested without a window.

use crate::app_state::HadesNativeState;
use crate::state::agent::ChatMessage;
use crate::state::TextFieldCapture;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

// Logic lives in the engine crate so it is testable; this panel draws it.
pub use vscode_rust_app::domain::shell::trajectory::*;

fn kind_icon(kind: RowKind) -> IconName {
    match kind {
        RowKind::Prompt => IconName::User,
        RowKind::Thought => IconName::Brain,
        RowKind::Step => IconName::ListChecks,
        RowKind::Tool => IconName::Terminal,
        RowKind::Response => IconName::MessageSquare,
    }
}

pub fn render_trajectory_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let rows = rows_cached(&state.chat_messages);
    let visible = filter_rows(&rows, &state.trajectory_filter, state.trajectory_failures_only);
    let failures = rows.iter().filter(|r| r.status == RowStatus::Failed).count();
    let tools = rows.iter().filter(|r| r.kind == RowKind::Tool).count();
    let capturing = state.text_capture == TextFieldCapture::TrajectoryFilter;

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_3()
        .gap_2()
        .overflow_hidden()
        // ── Header: counts + filter + failures switch ──
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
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
                                .child("MODEL TRAJECTORY"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(format!("{} steps · {tools} tools · {failures} failed", rows.len())),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        // Filter field: click to capture keys, Esc to release —
                        // the same pattern as the other panel filters.
                        .child(
                            div()
                                .flex_1()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_input)
                                .border_1()
                                .border_color(if capturing { theme.border_focus } else { theme.border_subtle })
                                .cursor_pointer()
                                .text_xs()
                                .text_color(if state.trajectory_filter.is_empty() {
                                    theme.text_subtle
                                } else {
                                    theme.text_primary
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.state.text_capture = TextFieldCapture::TrajectoryFilter;
                                        cx.notify();
                                    }),
                                )
                                .child(if state.trajectory_filter.is_empty() {
                                    if capturing { "type to filter…".to_string() } else { "filter steps".to_string() }
                                } else {
                                    state.trajectory_filter.clone()
                                }),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if state.trajectory_failures_only {
                                    rgba(0xef444433)
                                } else {
                                    theme.bg_raised
                                })
                                .border_1()
                                .border_color(theme.border_subtle)
                                .hover(|s| s.bg(theme.bg_hover))
                                .text_xs()
                                .text_color(if state.trajectory_failures_only {
                                    theme.status_red
                                } else {
                                    theme.text_muted
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.state.trajectory_failures_only =
                                            !this.state.trajectory_failures_only;
                                        cx.notify();
                                    }),
                                )
                                .child("failures"),
                        ),
                ),
        )
        // ── Timeline ──
        .child(
            div()
                .id("trajectory_scroll")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .gap_1()
                .overflow_y_scroll()
                .children(visible.into_iter().map(|(row_idx, row)| {
                    let expanded = state.trajectory_expanded.contains(&row_idx);
                    let has_detail = row.detail.is_some();
                    let status_color = match row.status {
                        RowStatus::Ok => theme.status_green,
                        RowStatus::Running => theme.status_yellow,
                        RowStatus::Failed => theme.status_red,
                        RowStatus::Plain => theme.text_subtle,
                    };
                    div()
                        .flex()
                        .flex_col()
                        .px_2()
                        .py_1p5()
                        .rounded(px(5.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(if row.status == RowStatus::Failed {
                            rgba(0xef444455)
                        } else {
                            theme.border_subtle
                        })
                        // Only a row with something to show reacts to a click.
                        .cursor_pointer()
                        .hover(|s| s.bg(if has_detail { theme.bg_hover } else { theme.bg_raised }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _e, _w, cx| {
                                if !has_detail {
                                    return;
                                }
                                if !this.state.trajectory_expanded.remove(&row_idx) {
                                    this.state.trajectory_expanded.insert(row_idx);
                                }
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .child(icon_12(kind_icon(row.kind), status_color))
                                .child(
                                    div()
                                        .px_1()
                                        .rounded(px(3.0))
                                        .bg(rgba(0xffffff0a))
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child(kind_label(row.kind)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .text_xs()
                                        .text_color(theme.text_primary)
                                        .child(row.title.clone()),
                                )
                                .children(row.duration_ms.map(|ms| {
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child(format_duration(ms))
                                })),
                        )
                        .children(
                            (expanded && has_detail)
                                .then(|| {
                                    div()
                                        .mt_1()
                                        .p_1p5()
                                        .rounded(px(4.0))
                                        .bg(theme.bg_editor)
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        // Long tool output is clipped: this is a
                                        // timeline, not a log viewer.
                                        .child(
                                            row.detail
                                                .as_deref()
                                                .unwrap_or("")
                                                .chars()
                                                .take(4000)
                                                .collect::<String>(),
                                        )
                                }),
                        )
                }))
                .children((rows.is_empty()).then(|| {
                    div()
                        .p_3()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("No steps yet. Send a prompt and the execution timeline fills in here.")
                })),
        )
}

pub struct TrajectoryPanel;

impl crate::panels::traits::AuxiliaryTab for TrajectoryPanel {
    fn id(&self) -> &'static str {
        "trajectory"
    }

    fn title(&self) -> &'static str {
        "TRAJECTORY"
    }

    fn icon(&self) -> IconName {
        IconName::ListTree
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_trajectory_panel(state, cx).into_any_element()
    }
}
