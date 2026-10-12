//! Automations — standing instructions that run on a schedule.
//!
//! The scheduling itself lives in
//! `vscode_rust_app::domain::services::automation`, which is where the tests
//! are. This panel creates, enables and deletes them, and the render tick in
//! `app.rs` fires whatever is due.
//!
//! Why this belongs in *this* IDE specifically: a recurring agent run costs
//! electricity rather than quota, so the thing that makes scheduled work
//! unattractive on a metered plan is exactly what makes it attractive here.

use crate::app_state::HadesNativeState;
use crate::state::TextFieldCapture;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;
use vscode_rust_app::domain::services::automation as auto;

/// One-line help for the schedule field. Shown permanently rather than only on
/// error: the accepted shapes are not guessable.
const SCHEDULE_HINT: &str = "every 30m · every 2h · daily 09:00 · mon 17:30";

pub fn render_automations_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let now = vscode_rust_app::domain::shell::chat_store::now_secs();

    let field = |label: &'static str,
                 value: String,
                 placeholder: &'static str,
                 capture: TextFieldCapture,
                 active: bool| {
        div()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(div().text_xs().text_color(theme.text_subtle).child(label))
            .child(
                div()
                    .px_2()
                    .py_1p5()
                    .rounded(px(4.0))
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(if active { theme.border_focus } else { theme.border_subtle })
                    .cursor_pointer()
                    .text_xs()
                    .text_color(if value.is_empty() { theme.text_subtle } else { theme.text_primary })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            this.state.text_capture = capture;
                            cx.notify();
                        }),
                    )
                    .child(if value.is_empty() { placeholder.to_string() } else { value }),
            )
    };

    let draft = div()
        .flex()
        .flex_col()
        .gap_2()
        .p_2p5()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_primary)
                .child("NEW AUTOMATION"),
        )
        .child(field(
            "Name",
            state.automation_draft_name.clone(),
            "Morning digest",
            TextFieldCapture::AutomationName,
            state.text_capture == TextFieldCapture::AutomationName,
        ))
        .child(field(
            "Prompt",
            state.automation_draft_prompt.clone(),
            "Summarise what changed since yesterday and flag anything broken",
            TextFieldCapture::AutomationPrompt,
            state.text_capture == TextFieldCapture::AutomationPrompt,
        ))
        .child(field(
            "Schedule",
            state.automation_draft_schedule.clone(),
            SCHEDULE_HINT,
            TextFieldCapture::AutomationSchedule,
            state.text_capture == TextFieldCapture::AutomationSchedule,
        ))
        .child(div().text_xs().text_color(theme.text_subtle).child(SCHEDULE_HINT))
        // The error sits next to the field that caused it and stays until it is
        // fixed; a toast is gone before it has been read.
        .children(state.automation_draft_error.as_ref().map(|e| {
            div()
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .border_1()
                .border_color(rgb(0xef4444))
                .text_xs()
                .text_color(rgb(0xef4444))
                .child(e.clone())
        }))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap_1p5()
                .px_3()
                .py_1p5()
                .rounded(px(4.0))
                .cursor_pointer()
                .bg(theme.accent)
                .hover(|s| s.opacity(0.85))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        if let Err(why) = this.state.add_automation_from_draft() {
                            this.state.automation_draft_error = Some(why);
                        }
                        cx.notify();
                    }),
                )
                .child(icon_12(IconName::Plus, theme.text_on_accent))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_on_accent)
                        .child("Add automation"),
                ),
        );

    let list = state.automations.iter().map(|a| {
        let id_toggle = a.id.clone();
        let id_remove = a.id.clone();
        let enabled = a.enabled;
        // "Never" rather than a fabricated time: an automation that has not run
        // yet is a different state from one that ran long ago.
        let last = a
            .last_run
            .map(vscode_rust_app::domain::shell::chat_store::relative_age)
            .unwrap_or_else(|| "never".to_string());
        let next = a
            .next_run(now)
            .map(|t| {
                let delta = t.saturating_sub(now);
                if delta <= 0 {
                    "due now".to_string()
                } else if delta < 3600 {
                    format!("in {}m", delta / 60)
                } else if delta < 86_400 {
                    format!("in {}h", delta / 3600)
                } else {
                    format!("in {}d", delta / 86_400)
                }
            })
            .unwrap_or_else(|| "—".to_string());

        div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2p5()
            .rounded(px(6.0))
            .bg(theme.bg_card)
            .border_1()
            .border_color(theme.border_subtle)
            .opacity(if enabled { 1.0 } else { 0.6 })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text_primary)
                            .child(a.name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .p_0p5()
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.bg_hover))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _e, _w, cx| {
                                            this.state.toggle_automation(&id_toggle);
                                            cx.notify();
                                        }),
                                    )
                                    .child(icon_12(
                                        if enabled { IconName::Pause } else { IconName::Play },
                                        if enabled { theme.accent } else { theme.text_subtle },
                                    )),
                            )
                            .child(
                                div()
                                    .p_0p5()
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.bg_hover))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _e, _w, cx| {
                                            this.state.remove_automation(&id_remove);
                                            cx.notify();
                                        }),
                                    )
                                    .child(icon_12(IconName::Trash, theme.text_subtle)),
                            ),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(a.prompt.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .text_color(theme.text_subtle)
                    .child(a.schedule.describe())
                    .child("·")
                    .child(format!("last {last}"))
                    .child("·")
                    .child(if enabled { format!("next {next}") } else { "paused".to_string() }),
            )
    });

    let is_empty = state.automations.is_empty();

    div()
        .id("automations_panel_scroll")
        .flex()
        .flex_col()
        .size_full()
        .p_2()
        .gap_2()
        .overflow_y_scroll()
        .child(
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child("Standing instructions. Each run opens its own conversation, so a \
                        scheduled run never lands in the middle of yours."),
        )
        .child(draft)
        .children(list)
        .children(is_empty.then(|| {
            div()
                .p_3()
                .text_xs()
                .text_color(theme.text_muted)
                .child("No automations yet.")
        }))
}

pub struct AutomationsPanel;

impl crate::panels::traits::WorkbenchPanel for AutomationsPanel {
    fn id(&self) -> &'static str {
        "automations"
    }

    fn title(&self) -> &'static str {
        "AUTOMATIONS"
    }

    fn icon(&self) -> IconName {
        IconName::Clock
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_automations_panel(state, cx).into_any_element()
    }
}
