//! Docked left/right sidebar containers, split out of `workspace.rs` to keep it
//! under the size ceiling. Each wraps its panel at the responsive width the
//! layout computed for this frame (see `ui::responsive::docked_widths`).

use crate::app_state::HadesNativeState;
use crate::panels::{render_right_sidebar_panel, PanelRegistry};
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub(crate) fn render_left_sidebar_w(
    eff_width: f32,
    state: &HadesNativeState,
    registry: &PanelRegistry,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    // In simple mode a stale advanced activity falls back to Explorer so the
    // panel never shows a tool whose activity-bar icon is hidden.
    let activity = if state.settings.advanced_mode || state.layout.activity.is_core() {
        state.layout.activity
    } else {
        crate::app_state::ActivityTab::Explorer
    };
    let panel_id = activity.id();

    div()
        .flex()
        .flex_col()
        .w(px(eff_width))
        .flex_shrink_0()
        .overflow_hidden()
        .h_full()
        .bg(theme.bg_sidebar)
        .border_r_1()
        .border_color(theme.border_subtle)
        .child(if let Some(panel) = registry.find_primary(panel_id) {
            panel.render(state, cx)
        } else {
            div()
                .p_4()
                .text_color(theme.text_muted)
                .child(format!("Panel '{panel_id}' not loaded."))
                .into_any_element()
        })
}

pub(crate) fn render_right_sidebar_w(
    eff_width: f32,
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;

    div()
        .flex()
        .flex_col()
        .w(px(eff_width))
        .flex_shrink_0()
        .overflow_hidden()
        .h_full()
        .bg(theme.bg_sidebar)
        .border_l_1()
        .border_color(theme.border_subtle)
        .child(render_right_sidebar_panel(state, cx))
}
