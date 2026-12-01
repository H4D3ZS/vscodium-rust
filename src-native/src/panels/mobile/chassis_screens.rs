use super::*;

pub(super) fn connecting_screen(theme: &Th) -> impl IntoElement {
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

pub(super) fn paused_screen(
    c: &Chassis,
    _theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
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
pub(super) fn offline_screen(theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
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

pub(super) fn status_icon(bg: u32, border: u32, icon: Rgba) -> impl IntoElement {
    div()
        .p_3()
        .rounded_full()
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .child(icon_14(IconName::Smartphone, icon))
}

pub(super) fn button(label: &'static str, bg: u32, hover: u32) -> Div {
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
