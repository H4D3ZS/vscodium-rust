use crate::app_state::HadesNativeState;
use crate::panels::traits::BottomPanelTab;
use crate::ui::icons::{icon_12, icon_14, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

// Job bookkeeping lives in the engine crate; this panel only draws it.
pub use vscode_rust_app::domain::shell::jobs::*;
pub struct JobsPanel;

impl Default for JobsPanel {
    fn default() -> Self {
        Self
    }
}

impl BottomPanelTab for JobsPanel {
    fn id(&self) -> &'static str {
        "jobs"
    }

    fn title(&self) -> &'static str {
        "JOBS"
    }

    fn badge(&self, state: &HadesNativeState) -> Option<String> {
        let count = state.jobs.running_count();
        if count > 0 {
            Some(count.to_string())
        } else {
            None
        }
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        let theme = &state.theme;
        let jobs_state = &state.jobs;
        let running = jobs_state.running_count();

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
                    .h(px(34.0))
                    .px_3()
                    .bg(theme.bg_titlebar)
                    .border_b_1()
                    .border_color(theme.border_subtle)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_1p5()
                                    .child(icon_12(IconName::Zap, theme.accent))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(theme.text_primary)
                                            .child(format!("{running} ACTIVE BACKGROUND JOBS"))
                                    )
                            )
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            // Clear Completed button
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(3.0))
                                    .bg(theme.bg_raised)
                                    .border_1()
                                    .border_color(theme.border_subtle)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.bg_hover))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                                        this.state.jobs.clear_completed();
                                        this.state.toast_manager.push_info("Cleared completed background jobs");
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.text_muted)
                                            .child("Clear Completed")
                                    )
                            )
                    )
            )
            // Jobs List View
            .child(
                div()
                    .id("jobs_list_scroll")
                    .flex()
                    .flex_col()
                    .size_full()
                    .overflow_y_scroll()
                    .p_3()
                    .gap_2()
                    .children(if jobs_state.jobs.is_empty() {
                        vec![
                            div()
                                .p_4()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child("No background jobs currently tracked.")
                                .into_any_element()
                        ]
                    } else {
                        jobs_state.jobs.iter().map(|job| {
                            let job_id = job.id.clone();
                            let status = job.status;
                            let is_running = status == JobStatus::Running;
                            let progress = job.progress;

                            let status_color = match status {
                                JobStatus::Running => theme.accent,
                                JobStatus::Completed => theme.status_green,
                                JobStatus::Failed => theme.status_red,
                                JobStatus::Cancelled => theme.text_muted,
                            };

                            div()
                                .flex()
                                .flex_col()
                                .p_2p5()
                                .rounded(px(6.0))
                                .bg(theme.bg_card)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .gap_1p5()
                                // Top row: Title, Status Chip, Cancel button
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .size(px(7.0))
                                                        .rounded_full()
                                                        .bg(status_color)
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(theme.text_primary)
                                                        .child(job.name.clone())
                                                )
                                                .child(
                                                    div()
                                                        .px_1p5()
                                                        .py_0p5()
                                                        .rounded(px(3.0))
                                                        .bg(status_color.opacity(0.15))
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(status_color)
                                                        .child(status.as_str())
                                                )
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.text_muted)
                                                        .child(job.elapsed_label(
                                                            crate::state::chat_store::now_secs(),
                                                        ))
                                                )
                                                .children((is_running && job.cancellable).then(|| {
                                                    div()
                                                        .p_1()
                                                        .rounded(px(3.0))
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(theme.bg_hover))
                                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                                            this.state.jobs.cancel(&job_id);
                                                            this.state.toast_manager.push_info("Cancelled job");
                                                            cx.notify();
                                                        }))
                                                        .child(icon_12(IconName::X, theme.text_muted))
                                                }))
                                        )
                                )
                                // Description row
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child(job.description.clone())
                                )
                                // Progress bar row
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_1()
                                                .h(px(4.0))
                                                .rounded_full()
                                                .bg(theme.bg_raised)
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .w(px(progress as f32 * 3.0)) // Visual width scaled
                                                        .bg(status_color)
                                                )
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_muted)
                                                .child(format!("{progress}%"))
                                        )
                                )
                                .into_any_element()
                        }).collect()
                    })
            )
            .into_any_element()
    }
}
