//! Engine log — what the engine is telling the UI.
//!
//! Ported from upstream's developer-tools pane. Every `EditorState::emit`
//! lands in the native sink, which keeps a bounded history; this shows it.
//! That covers the events no panel consumes yet (index progress, LSP
//! diagnostics, file changes, subagent progress), which is exactly what you
//! need when the UI looks idle and the engine is not.

use crate::app_state::HadesNativeState;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub fn render_engine_log_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let events = crate::engine_events::history();

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_2()
        .gap_1p5()
        .overflow_hidden()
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
                        .child(format!("ENGINE EVENTS ({})", events.len())),
                )
                .child(
                    div()
                        .p_1()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_t, _e, _w, cx| {
                                crate::engine_events::clear_history();
                                cx.notify();
                            }),
                        )
                        .child(icon_12(IconName::Trash, theme.text_subtle)),
                ),
        )
        .child(
            div()
                .id("engine_log_scroll")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                // Newest first: the reason you opened this panel just happened.
                .children(events.iter().rev().map(|e| {
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap_1p5()
                        .py_0p5()
                        .child(
                            div()
                                .w(px(52.0))
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(format!("{:.1}s", e.at)),
                        )
                        .child(
                            div()
                                .w(px(150.0))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.accent)
                                .child(e.name.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(e.summary.clone()),
                        )
                }))
                .children(events.is_empty().then(|| {
                    div()
                        .p_2()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("No engine events yet. Index progress, tool permission requests, LSP diagnostics and file changes land here.")
                })),
        )
}

pub struct EngineLogPanel;

impl crate::panels::traits::BottomPanelTab for EngineLogPanel {
    fn id(&self) -> &'static str {
        "engine_log"
    }

    fn title(&self) -> &'static str {
        "ENGINE LOG"
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_engine_log_panel(state, cx).into_any_element()
    }
}
