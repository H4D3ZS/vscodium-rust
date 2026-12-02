//! The right sidebar's sub-navigation header (CHAT / STUDIO / DEVICES / … tabs
//! plus the utility icons), split out of `agent_studio.rs`. The tab strip
//! scrolls horizontally so it never crowds the utility icons on a narrow panel.

use crate::app_state::{HadesNativeState, RightSidebarTab};
use crate::ui::icons::{ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

/// The whole header row: a horizontally-scrolling tab strip on the left and the
/// utility icons pinned on the right.
pub(crate) fn render_right_panel_tab_header(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .h(px(28.0))
        .px_2()
        .bg(theme.bg_sidebar)
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(render_tab_strip(state, cx))
        .child(render_header_utilities(state, cx))
}

/// The scrolling sub-navigation tabs. `flex_1` + `min_w(0)` + `overflow_x_scroll`
/// let the strip shrink and scroll instead of pushing the utilities off-panel.
fn render_tab_strip(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let theme = &state.theme;
    let active_tab = state.layout.right_tab;
    div()
        .id("right_panel_tabs")
        .flex()
        .flex_1()
        .min_w(px(0.0))
        .overflow_x_scroll()
        .flex_row()
        .items_center()
        .gap_3()
        .children(
            [
                (RightSidebarTab::AgentChat, "CHAT"),
                (RightSidebarTab::AgentStudio, "STUDIO"),
                (RightSidebarTab::Mobile, "DEVICES"),
                (RightSidebarTab::Kortex, "KORTEX"),
                (RightSidebarTab::VectorSearch, "VECTOR"),
                (RightSidebarTab::Trajectory, "TRAJECTORY"),
                (RightSidebarTab::History, "HISTORY"),
                (RightSidebarTab::Craft, "CRAFT"),
            ]
            .into_iter()
            .filter(|(t, _)| cfg!(feature = "craft") || *t != RightSidebarTab::Craft)
            .map(|(tab, label)| {
                let is_sel = active_tab == tab;
                div()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(if is_sel {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if is_sel {
                        theme.text_primary
                    } else {
                        theme.text_subtle
                    })
                    .border_b_2()
                    .border_color(if is_sel {
                        theme.accent
                    } else {
                        theme.bg_sidebar
                    })
                    .pb_0p5()
                    .hover(|s| s.text_color(theme.text_primary))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event, _window, cx| {
                            this.state.layout.right_tab = tab;
                            this.state.layout.right_open = true;
                            cx.notify();
                        }),
                    )
                    .child(label)
            }),
        )
}

/// The utility icons pinned to the right of the header, each built from the
/// shared [`header_icon_button`] primitive.
fn render_header_utilities(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let hover = theme.text_primary;
    let eye_color = if state.vision_chat_enabled {
        theme.accent
    } else {
        theme.text_subtle
    };
    let health_color = match state.inference_health.status {
        crate::ui::InferenceStatus::Connected => theme.status_green,
        crate::ui::InferenceStatus::Checking => theme.status_yellow,
        crate::ui::InferenceStatus::Disconnected => theme.text_subtle,
    };
    let phone_color = if state.layout.iphone_open {
        theme.accent
    } else {
        theme.text_subtle
    };
    div()
        .flex()
        .flex_shrink_0()
        .ml_2()
        .flex_row()
        .items_center()
        .gap_2()
        .child(header_icon_button(
            IconName::Eye,
            eye_color,
            hover,
            cx.listener(|this, _e, _w, cx| {
                this.state.toggle_vision_chat();
                cx.notify();
            }),
        ))
        .child(header_icon_button(
            IconName::Cpu,
            health_color,
            hover,
            cx.listener(|this, _e, _w, cx| {
                this.state.toggle_inference_health();
                cx.notify();
            }),
        ))
        .child(header_icon_button(
            IconName::Settings,
            theme.text_subtle,
            hover,
            cx.listener(|this, _e, _w, cx| {
                this.state
                    .set_activity(crate::app_state::ActivityTab::Settings);
                this.state.layout.left_open = true;
                cx.notify();
            }),
        ))
        .child(header_icon_button(
            IconName::Info,
            rgb(0x3b82f6),
            hover,
            cx.listener(|this, _e, _w, cx| {
                this.state.toast_manager.push_info(
                    "Command Reference: /doctor, /help, /tools, /diff, /commit, /compact",
                );
                cx.notify();
            }),
        ))
        .child(header_icon_button(
            IconName::Smartphone,
            phone_color,
            hover,
            cx.listener(|this, _e, _w, cx| {
                this.state.layout.iphone_open = !this.state.layout.iphone_open;
                cx.notify();
            }),
        ))
        .child(header_icon_button(
            IconName::X,
            theme.text_subtle,
            hover,
            cx.listener(|this, _e, _w, cx| {
                this.state.layout.right_open = false;
                cx.notify();
            }),
        ))
}

/// A header utility icon: a clickable 12px icon that lightens to `hover_color`
/// on hover. The shared primitive the utility row is built from.
fn header_icon_button(
    icon: IconName,
    color: impl Into<Rgba>,
    hover_color: impl Into<Rgba>,
    handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let hover_color = hover_color.into();
    div()
        .cursor_pointer()
        .hover(move |s| s.text_color(hover_color))
        .on_mouse_down(MouseButton::Left, handler)
        .child(ui_icon(icon, 12.0, color.into()))
}
