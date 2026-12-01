//! Computer Use — arm, disarm and watch what the agent does to this machine.
//!
//! The capability and its gate live in the engine
//! (`::engine::domain::cua`); this panel is the visible control for it.
//! That visibility is the point: a capability that can click "Confirm" on
//! anything must have an obvious switch and an obvious kill, not just an env
//! var. The stop control is deliberately the largest thing here.
//!
//! Nothing in `render` touches the mouse, the keyboard or the screen. Reading
//! the display size opens an input connection, which on macOS can raise a
//! permission prompt — doing that from a 16ms render tick would prompt in a
//! loop. So probing happens on click, and the result is cached in state.

use crate::app_state::HadesNativeState;
use crate::ui::icons::{icon_12, icon_14, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;
use ::engine::domain::cua;

/// Per-platform note on what the OS still has to allow. Capture and input are
/// gated separately, and on macOS both prompts are easy to miss.
fn permission_note() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS: grant both Screen Recording (capture) and Accessibility (mouse and keyboard) \
         in System Settings → Privacy & Security. Without Accessibility, input silently does \
         nothing."
    } else if cfg!(target_os = "windows") {
        "Windows: no extra permission needed. Input cannot reach windows running elevated \
         unless this app is elevated too."
    } else {
        "Linux: X11 works directly. On Wayland, capture needs grim and input goes through the \
         portal, which may refuse it."
    }
}

pub fn render_computer_use_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let armed = cua::is_enabled();
    let actions = cua::action_count();

    let danger = rgb(0xef4444);
    let ok = rgb(0x22c55e);

    // ── Armed state + the kill switch ──
    let status = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_2p5()
        .py_2()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(if armed { danger } else { theme.border_subtle })
        .child(icon_14(
            if armed { IconName::Crosshair } else { IconName::Power },
            if armed { danger } else { theme.text_subtle },
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if armed { danger } else { theme.text_subtle })
                        .child(if armed { "ARMED" } else { "DISARMED" }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(if armed {
                            "The agent can see the screen and drive input."
                        } else {
                            "The agent cannot see the screen or move the pointer."
                        }),
                ),
        );

    let toggle = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap_1p5()
        .px_3()
        .py_2()
        .rounded(px(6.0))
        .cursor_pointer()
        .bg(if armed { danger } else { theme.bg_card })
        .border_1()
        .border_color(if armed { danger } else { theme.border_subtle })
        .child(icon_14(
            if armed { IconName::CircleStop } else { IconName::Play },
            if armed { rgb(0xffffff) } else { theme.text_primary },
        ))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(if armed { rgb(0xffffff) } else { theme.text_primary })
                .child(if armed { "DISARM — stop all input" } else { "Arm Computer Use" }),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| {
                if cua::is_enabled() {
                    cua::disarm();
                    this.state
                        .toast_manager
                        .push_info("Computer Use disarmed — the agent can no longer act");
                } else {
                    cua::set_enabled(true);
                    this.state.toast_manager.push_warning(
                        "Computer Use armed — the agent can now click and type on this machine",
                    );
                }
                cx.notify();
            }),
        );

    // ── Consent, bounded ──
    //
    // Without this, every action raises a dialog and the only escape is global
    // YOLO — which also un-gates `run_command` and `git_push`. A grant here is
    // narrower in every direction and expires on its own.
    let grant = cua::permission::current();
    let grant_row = match &grant {
        Some(g) => div()
            .flex()
            .flex_col()
            .gap_1p5()
            .px_2p5()
            .py_2()
            .rounded(px(6.0))
            .bg(theme.bg_card)
            .border_1()
            .border_color(ok)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(ok)
                    .child(format!(
                        "GRANTED — {} actions, {}s left{}",
                        g.actions_left,
                        (g.expires_at
                            - std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs() as i64)
                                .unwrap_or(0))
                        .max(0),
                        if g.allow_writes { "" } else { ", read-only" }
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .px_2()
                    .py_1p5()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .hover(|s| s.bg(theme.bg_hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            cua::permission::revoke();
                            this.state
                                .toast_manager
                                .push_info("Computer Use consent revoked");
                            cx.notify();
                        }),
                    )
                    .text_xs()
                    .text_color(theme.text_primary)
                    .child("Revoke consent"),
            )
            .into_any_element(),
        None => {
            let offer = |label: &'static str, actions: u32, secs: i64, writes: bool| {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .px_2()
                    .py_1p5()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .hover(|s| s.bg(theme.bg_hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            cua::permission::grant(actions, secs, writes, None);
                            this.state.toast_manager.push_warning(&format!(
                                "Computer Use: {actions} actions allowed for {}m without asking",
                                secs / 60
                            ));
                            cx.notify();
                        }),
                    )
                    .text_xs()
                    .text_color(theme.text_primary)
                    .child(label)
            };
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("Allow without asking each time:"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_1p5()
                        // Look-only first: it is the safe default and covers a
                        // lot of real agent work.
                        .child(offer("Look only, 5m", 100, 300, false))
                        .child(offer("50 actions, 5m", 50, 300, true)),
                )
                .into_any_element()
        }
    };

    // ── Probe: the one place that opens a connection to the display ──
    let probe = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1p5()
        .px_2p5()
        .py_1p5()
        .rounded(px(6.0))
        .cursor_pointer()
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .child(icon_12(IconName::Monitor, theme.text_subtle))
        .child(
            div()
                .text_xs()
                .text_color(theme.text_primary)
                .child("Check screen + permissions"),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _e, _w, cx| {
                // Reported through the same path the agent uses, so a failure
                // here is exactly the failure the agent would hit.
                this.state.devices.cua_probe = Some(match cua::input::screen_size() {
                    Ok((w, h)) => format!("Display {w}×{h}, input reachable"),
                    Err(why) => format!("{why}"),
                });
                cx.notify();
            }),
        );

    let probe_line = state.devices.cua_probe.as_ref().map(|text| {
        let bad = !text.contains("reachable");
        div()
            .px_2p5()
            .py_1p5()
            .rounded(px(6.0))
            .bg(theme.bg_card)
            .border_1()
            .border_color(if bad { danger } else { ok })
            .text_xs()
            .text_color(if bad { danger } else { theme.text_primary })
            .child(text.clone())
    });

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_2()
        .gap_2()
        .overflow_hidden()
        .child(
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child("The agent sees the screen and drives the mouse and keyboard. \
                        Every action still asks for permission unless auto-approve is on."),
        )
        .child(status)
        .child(toggle)
        .children(armed.then_some(grant_row))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(div().text_xs().text_color(theme.text_subtle).child("Actions"))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(format!("{actions}")),
                ),
        )
        .child(probe)
        .children(probe_line)
        .child(
            div()
                .px_2p5()
                .py_1p5()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .text_color(theme.text_subtle)
                .child(permission_note()),
        )
}

pub struct ComputerUsePanel;

impl crate::panels::traits::WorkbenchPanel for ComputerUsePanel {
    fn id(&self) -> &'static str {
        "computer_use"
    }

    fn title(&self) -> &'static str {
        "COMPUTER USE"
    }

    fn icon(&self) -> IconName {
        IconName::Crosshair
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_computer_use_panel(state, cx).into_any_element()
    }
}
