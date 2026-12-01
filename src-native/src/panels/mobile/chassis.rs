use super::touch::{self, Gesture};
use super::*;
use crate::domain::layout::FocusedPanel;
use std::sync::Arc;

/// What the chassis needs to know about the selected iPhone.
pub(super) struct Chassis<'a> {
    pub udid: &'a str,
    pub name: &'a str,
    pub ios: &'a str,
    pub has_device: bool,
    pub mirror_active: bool,
}

fn px_xy(p: Point<Pixels>) -> (f32, f32) {
    (p.x.into(), p.y.into())
}

fn button(label: &'static str, bg: u32, hover: u32) -> Div {
    div()
        .px_4()
        .py_1p5()
        .rounded(px(6.0))
        .bg(rgb(bg))
        .hover(move |s| s.bg(rgb(hover)))
        .cursor_pointer()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0xffffff))
        .child(label)
}

pub(super) fn render_physical_iphone_xr_chassis(
    state: &HadesNativeState,
    c: &Chassis,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let focused = state.layout.focused == FocusedPanel::DeviceMirror;
    let live = c.has_device && c.mirror_active;
    let udid = c.udid.to_string();
    let udid_scroll = udid.clone();
    div()
        .relative()
        .flex()
        .flex_col()
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .rounded(px(22.0))
        .bg(rgb(0x000000))
        .border_2()
        .border_color(if focused {
            rgb(0x007acc)
        } else {
            rgb(0x232738)
        })
        .shadow_xl()
        .overflow_hidden()
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                this.state.layout.focused = FocusedPanel::DeviceMirror;
                window.focus(&this.focus_handle, cx);
                if live {
                    let (x, y) = px_xy(event.position);
                    touch::press(x, y);
                }
                cx.notify();
            }),
        )
        .on_mouse_move(
            cx.listener(move |_this, event: &MouseMoveEvent, _window, cx| {
                let (x, y) = px_xy(event.position);
                if live && touch::drag(x, y) {
                    cx.notify();
                }
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener({
                let (has_device, mirror_active, udid) =
                    (c.has_device, c.mirror_active, udid.clone());
                move |this, event: &MouseUpEvent, _window, cx| {
                    if !has_device {
                        this.state
                            .toast_manager
                            .push_info("Device offline. Connect an iPhone via USB.");
                    } else if !mirror_active {
                        this.state.toast_manager.push_info(
                            "Mirror paused. Click 'Start' to activate live touch stream.",
                        );
                    } else {
                        let (x, y) = px_xy(event.position);
                        if let Some(g) = touch::release(x, y) {
                            send_gesture(this, &udid, g);
                            cx.notify();
                        }
                    }
                }
            }),
        )
        .on_scroll_wheel(
            cx.listener(move |_this, event: &ScrollWheelEvent, _window, cx| {
                if !live {
                    return;
                }
                let dy: f32 = match event.delta {
                    ScrollDelta::Lines(d) => -d.y * 30.0,
                    ScrollDelta::Pixels(d) => -f32::from(d.y),
                };
                crate::panels::apex::send_device_scroll_background(udid_scroll.clone(), dy);
                cx.notify();
            }),
        )
        // Screen canvas: records the laid-out bounds so pointer positions map onto the phone.
        .child(
            canvas(
                |bounds, _window, _cx| {
                    let (ox, oy) = px_xy(bounds.origin);
                    touch::set_bounds((
                        ox,
                        oy,
                        bounds.size.width.into(),
                        bounds.size.height.into(),
                    ));
                },
                |_bounds, _, _window, _cx| {},
            )
            .size_full()
            .absolute()
            .inset_0(),
        )
        .child(screen(c, theme, cx))
}

fn send_gesture(this: &mut HadesAppView, udid: &str, g: Gesture) {
    use crate::panels::apex::{send_device_swipe_background, send_device_tap_background};
    let toasts = &mut this.state.toast_manager;
    match g {
        Gesture::Tap { nx, ny } => {
            send_device_tap_background(udid.to_string(), nx, ny);
            toasts.push_info(&format!(
                "Tap at ({:.0}, {:.0})",
                nx * touch::PT_W,
                ny * touch::PT_H
            ));
        }
        Gesture::Swipe { from, to, duration } => {
            send_device_swipe_background(udid.to_string(), from.0, from.1, to.0, to.1, duration);
            toasts.push_info(&format!(
                "Swipe ({:.0},{:.0}) -> ({:.0},{:.0})",
                from.0 * touch::PT_W,
                from.1 * touch::PT_H,
                to.0 * touch::PT_W,
                to.1 * touch::PT_H
            ));
        }
    }
}

fn screen(c: &Chassis, theme: &Th, cx: &mut Context<HadesAppView>) -> AnyElement {
    match (c.has_device, c.mirror_active) {
        (true, true) => match crate::panels::apex::get_live_screen_frame() {
            Some(frame) => live_screen(frame, c.udid, cx).into_any_element(),
            None => connecting_screen(theme).into_any_element(),
        },
        (true, false) => paused_screen(c, theme, cx).into_any_element(),
        _ => offline_screen(theme, cx).into_any_element(),
    }
}

fn live_screen(
    frame: Arc<RenderImage>,
    udid: &str,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .relative()
        .size_full()
        .child(
            img(crate::panels::live_frame::painted(frame))
                .size_full()
                .object_fit(ObjectFit::Contain),
        )
        .child(dynamic_island())
        .children(ripple())
        .child(home_bar(udid.to_string(), cx))
}

fn dynamic_island() -> impl IntoElement {
    let dot = |size: f32, bg: u32| div().w(px(size)).h(px(size)).rounded_full().bg(rgb(bg));
    div()
        .absolute()
        .top_2()
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .w(px(72.0))
                .h(px(18.0))
                .rounded(px(9.0))
                .bg(rgb(0x000000))
                .border_1()
                .border_color(rgb(0x1a1d28))
                .shadow_md()
                .flex()
                .items_center()
                .justify_between()
                .px_2()
                .child(dot(6.0, 0x0a101f).border_1().border_color(rgb(0x1c2b45)))
                .child(
                    div()
                        .w(px(28.0))
                        .h(px(2.5))
                        .rounded_full()
                        .bg(rgb(0x1a1d28)),
                )
                .child(dot(5.0, 0x0c1322)),
        )
}

/// Expanding ring under the last pointer position for 350 ms.
fn ripple() -> Option<impl IntoElement> {
    let (x, y, ms) = touch::live_ripple()?;
    let radius = (12.0f32 + ms as f32 * 0.03).min(22.0);
    Some(
        div()
            .absolute()
            .left(px(x - radius))
            .top(px(y - radius))
            .w(px(radius * 2.0))
            .h(px(radius * 2.0))
            .rounded_full()
            .border_2()
            .border_color(rgba(0x38bdf8dd))
            .bg(rgba(0x38bdf833))
            .shadow_lg(),
    )
}

/// Bottom home-bar indicator (iPhone Mirroring UX); clicking it sends the home button.
fn home_bar(udid: String, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
        .absolute()
        .bottom_2()
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .w(px(100.0))
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(rgba(0xffffffaa))
                .hover(|s| s.bg(rgb(0xffffff)))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _e, _w, cx| {
                        crate::panels::apex::send_device_hardware_button_background(
                            udid.clone(),
                            "home",
                        );
                        this.state
                            .toast_manager
                            .push_info("Home Screen Gesture Sent");
                        cx.notify();
                    }),
                ),
        )
}

fn connecting_screen(theme: &Th) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .size_full()
        .gap_2()
        .p_4()
        .bg(rgb(0x07090e))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0x38bdf8))
                .child("Connecting to iPhone USB Stream..."),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child("Frames are decoded in memory; no frame rate is measured"),
        )
}

fn status_icon(bg: u32, border: u32, icon: Rgba) -> impl IntoElement {
    div()
        .p_3()
        .rounded_full()
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .child(icon_14(IconName::Smartphone, icon))
}

fn paused_screen(c: &Chassis, _theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let go_ios_udid = c.udid.to_string();
    let coredevice_udid = go_ios_udid.clone();
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .size_full()
        .gap_3()
        .p_4()
        .bg(rgb(0x0a0d14))
        .child(status_icon(0x131d2e, 0x1d4ed8, rgb(0x60a5fa)))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .child(c.name.to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(0x94a3b8))
                        .child(format!("iOS {} • USB Connected", c.ios)),
                ),
        )
        .child(
            div()
                .flex()
                .gap_2()
                .child(
                    button("▶ Start Live Mirror", 0x007acc, 0x0066aa).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            crate::panels::apex::start_screen_mirror_background(
                                go_ios_udid.clone(),
                            );
                            this.state.toast_manager.push_info("Screen mirror started");
                            cx.notify();
                        }),
                    ),
                )
                // Real CoreDevice protocol (usbmux -> RSD tunnel -> DisplayService -> HEVC/RTP, pure
                // Rust via the `idevice` crate) instead of the go-ios MJPEG screenshot stream above.
                // Real video + modern HID taps for iOS 17+, but opens in its own `mpv` window rather
                // than rendering inline here; see domain::mobile::coredevice::mirror_core.
                .child(
                    button("⚡ CoreDevice Mirror (iOS 17+)", 0x7c3aed, 0x6d28d9).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            crate::panels::apex::start_coredevice_mirror_background(
                                coredevice_udid.clone(),
                            );
                            this.state
                                .toast_manager
                                .push_info("CoreDevice mirror starting — opens in an mpv window");
                            cx.notify();
                        }),
                    ),
                ),
        )
}

/// "No device" used to mean only "no USB cable", which read as broken on a Mac with Xcode and
/// simulators running. The simulator list lives in the engine's `sim_devices`, which is
/// deliberately Tauri-free so this build can see it.
fn offline_screen(theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let sims = ::engine::domain::mobile::sim_devices::list();
    let hint = if sims.is_empty() {
        "Connect iPhone via USB cable to mirror".to_string()
    } else {
        format!("No USB device. {} simulator(s) available:", sims.len())
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .size_full()
        .gap_3()
        .p_4()
        .bg(rgb(0x07090e))
        .child(status_icon(0x1c1317, 0x5c1d24, rgb(0xf87171)))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xfca5a5))
                        .child("NO DEVICE DETECTED"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .text_center()
                        .child(hint),
                )
                .children(sims.iter().take(4).map(|d| {
                    div()
                        .text_xs()
                        .text_color(if d.booted {
                            rgb(0x4ade80)
                        } else {
                            theme.text_subtle
                        })
                        .child(format!(
                            "{}  {}{}",
                            d.name,
                            d.runtime,
                            if d.booted { "  (booted)" } else { "" }
                        ))
                })),
        )
        .child(
            div()
                .px_4()
                .py_1p5()
                .rounded(px(6.0))
                .bg(rgb(0x1a2233))
                .border_1()
                .border_color(rgb(0x2d3a54))
                .hover(|s| s.bg(rgb(0x243048)))
                .cursor_pointer()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0x38bdf8))
                .child("Scan Devices")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        crate::panels::apex::trigger_device_refresh();
                        this.state
                            .toast_manager
                            .push_info("Scanning USB mux for connected iOS devices...");
                        cx.notify();
                    }),
                ),
        )
}
