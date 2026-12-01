//! Settings > Agent > Permissions: the auto-mode taint guard switch and the
//! list of web hosts the agent may fetch from.

use crate::app_state::HadesNativeState;
use crate::HadesAppView;
use ::engine::domain::exfil::safe_fetch;
use gpui_kit::gpui::*;

fn chip(label: &str, on: bool, state: &HadesNativeState) -> Div {
    let theme = &state.theme;
    div()
        .px_2p5()
        .py_1()
        .rounded(px(5.0))
        .cursor_pointer()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .bg(if on {
            rgba(0x22c55e20)
        } else {
            theme.bg_raised
        })
        .border_1()
        .border_color(if on {
            theme.status_green
        } else {
            theme.border_subtle
        })
        .text_color(if on {
            theme.status_green
        } else {
            theme.text_subtle
        })
        .hover(|s| s.bg(theme.bg_hover))
        .child(label.to_string())
}

fn host_row(host: String, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> Div {
    let theme = &state.theme;
    let target = host.clone();
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .child(div().text_xs().text_color(theme.text_primary).child(host))
        .child(chip("Remove", false, state).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_this, _e, _w, cx| {
                safe_fetch::remove_host(&target);
                cx.notify();
            }),
        ))
}

pub fn render(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
    let theme = &state.theme;
    let guard = state.settings.auto_mode_taint_guard;
    let hosts = safe_fetch::approved_hosts();
    let mut list = div().flex().flex_col().gap_1();
    if hosts.is_empty() {
        list = list.child(
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child("No approved hosts yet."),
        );
    }
    for h in hosts {
        list = list.child(host_row(h, state, cx));
    }
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_3()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(theme.text_primary).child("Auto mode safety"))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().text_xs().text_color(theme.text_muted).child(
                    "Taint guard: after untrusted content (web pages, outside files, MCP or skill output) auto mode asks once before the next dangerous action",
                ))
                .child(chip(if guard { "✓ Enabled" } else { "○ Disabled" }, guard, state).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.state.settings.auto_mode_taint_guard = !this.state.settings.auto_mode_taint_guard;
                        this.state.sync_taint_guard();
                        this.state.save_preferences();
                        cx.notify();
                    }),
                )),
        )
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(theme.text_primary).child("Approved web hosts"))
        .child(div().text_xs().text_color(theme.text_muted).child(
            "Hosts the agent may fetch from. Private and loopback addresses stay blocked regardless. Removing a host asks again next time.",
        ))
        .child(list)
        .into_any_element()
}
