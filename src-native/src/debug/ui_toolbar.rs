//! Run & Debug toolbar: continue/pause, step over/in/out, restart, stop.

use super::controller::Cmd;
use super::state::DebugSessionStatus;
use crate::app_state::HadesNativeState;
use crate::theme::Theme;
use crate::ui::icons::{icon_14, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::prelude::FluentBuilder;
use gpui_kit::gpui::*;

type Action = fn(&mut HadesAppView);

fn button(theme: &Theme, id: &'static str, icon: IconName, color: Rgba, enabled: bool, act: Action, cx: &mut Context<HadesAppView>) -> AnyElement {
    div()
        .id(id)
        .p_1()
        .rounded(px(3.0))
        .opacity(if enabled { 1.0 } else { 0.35 })
        .when(enabled, |d| {
            d.cursor_pointer().hover(|s| s.bg(theme.bg_hover)).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _e, _w, cx| {
                    act(this);
                    cx.notify();
                }),
            )
        })
        .child(icon_14(icon, color))
        .into_any_element()
}

fn send(this: &mut HadesAppView, cmd: Cmd) {
    this.state.debug.send(cmd);
}

pub fn toolbar(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
    let theme = &state.theme;
    let d = &state.debug;
    let paused = d.is_paused();
    let running = d.session_status == DebugSessionStatus::Running;
    let live = d.adapter_attached;
    let name = d.session_name.clone().unwrap_or_else(|| "Debugging".into());
    let dot = if paused { theme.status_yellow } else { theme.status_green };
    let first = if !d.is_debugging() || paused {
        button(theme, "dbg-run", IconName::Play, theme.status_green, true, |t| t.state.debug_continue_or_run(), cx)
    } else {
        button(theme, "dbg-pause", IconName::Pause, theme.status_yellow, live && running, |t| send(t, Cmd::Pause), cx)
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(theme.border_subtle)
        .bg(theme.bg_raised)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(if d.is_debugging() { dot } else { theme.text_subtle }))
                .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(theme.text_primary).child(if d.is_debugging() { name } else { "Run & Debug".into() })),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(first)
                .child(button(theme, "dbg-over", IconName::StepForward, theme.accent, paused, |t| send(t, Cmd::Next), cx))
                .child(button(theme, "dbg-in", IconName::CornerDownRight, theme.accent, paused, |t| send(t, Cmd::StepIn), cx))
                .child(button(theme, "dbg-out", IconName::ChevronUp, theme.accent, paused, |t| send(t, Cmd::StepOut), cx))
                .child(button(theme, "dbg-restart", IconName::RefreshCw, theme.status_yellow, d.is_debugging(), |t| t.state.debug_restart(), cx))
                .child(button(theme, "dbg-stop", IconName::Square, theme.status_red, d.is_debugging(), |t| t.state.debug.stop_session(), cx)),
        )
        .into_any_element()
}
