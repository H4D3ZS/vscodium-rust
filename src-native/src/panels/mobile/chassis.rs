use super::*;


pub(super) static TOUCH_START_POS: std::sync::OnceLock<std::sync::RwLock<Option<(f64, f64, std::time::Instant)>>> =
    std::sync::OnceLock::new();
pub(super) static MOBILE_SCREEN_BOUNDS: std::sync::OnceLock<std::sync::RwLock<Option<(f32, f32, f32, f32)>>> =
    std::sync::OnceLock::new();
pub(super) static MOBILE_TOUCH_RIPPLE: std::sync::OnceLock<std::sync::RwLock<Option<(f32, f32, std::time::Instant)>>> =
    std::sync::OnceLock::new();
// ─────────────────────────────────────────────────────────────────────────────
pub(super) fn render_physical_iphone_xr_chassis(
    state: &HadesNativeState,
    dev_udid: &str,
    dev_name: &str,
    _dev_model: &str,
    dev_ios: &str,
    has_device: bool,
    mirror_active: bool,
    _last_touch: Option<(f64, f64)>,
    _fg_app: Option<String>,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let udid_up = dev_udid.to_string();
    let udid_scroll = dev_udid.to_string();
    let udid_home = dev_udid.to_string();
    let is_device_mirror_focused = state.layout.focused == crate::domain::layout::FocusedPanel::DeviceMirror;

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
        .border_color(if is_device_mirror_focused {
            rgb(0x007acc)
        } else {
            rgb(0x232738)
        })
        .shadow_xl()
        .overflow_hidden()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, cx.listener({
            move |this, event: &MouseDownEvent, window, cx| {
                this.state.layout.focused = crate::domain::layout::FocusedPanel::DeviceMirror;
                window.focus(&this.focus_handle, cx);
                if !has_device || !mirror_active {
                    cx.notify();
                    return;
                }
                let (ox, oy, w, h) = MOBILE_SCREEN_BOUNDS
                    .get_or_init(|| std::sync::RwLock::new(None))
                    .read()
                    .ok()
                    .and_then(|g| *g)
                    .unwrap_or((0.0, 0.0, 390.0, 844.0));

                let click_x: f32 = event.position.x.into();
                let click_y: f32 = event.position.y.into();

                let local_x = (click_x - ox).clamp(0.0, w);
                let local_y = (click_y - oy).clamp(0.0, h);

                if let Ok(mut lock) = TOUCH_START_POS.get_or_init(|| std::sync::RwLock::new(None)).write() {
                    *lock = Some((local_x as f64, local_y as f64, std::time::Instant::now()));
                }
                if let Ok(mut r) = MOBILE_TOUCH_RIPPLE.get_or_init(|| std::sync::RwLock::new(None)).write() {
                    *r = Some((local_x, local_y, std::time::Instant::now()));
                }
                cx.notify();
            }
        }))
        .on_mouse_move(cx.listener({
            move |_this, event: &MouseMoveEvent, _window, cx| {
                if !has_device || !mirror_active {
                    return;
                }
                if let Ok(lock) = TOUCH_START_POS.get_or_init(|| std::sync::RwLock::new(None)).read() {
                    if lock.is_some() {
                        let (ox, oy, w, h) = MOBILE_SCREEN_BOUNDS
                            .get_or_init(|| std::sync::RwLock::new(None))
                            .read()
                            .ok()
                            .and_then(|g| *g)
                            .unwrap_or((0.0, 0.0, 390.0, 844.0));
                        let mx: f32 = event.position.x.into();
                        let my: f32 = event.position.y.into();
                        let lx = (mx - ox).clamp(0.0, w);
                        let ly = (my - oy).clamp(0.0, h);
                        if let Ok(mut r) = MOBILE_TOUCH_RIPPLE.get_or_init(|| std::sync::RwLock::new(None)).write() {
                            *r = Some((lx, ly, std::time::Instant::now()));
                        }
                        cx.notify();
                    }
                }
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener({
            let u = udid_up.clone();
            move |this, event: &MouseUpEvent, _window, cx| {
                if !has_device {
                    this.state.toast_manager.push_info("Device offline. Connect an iPhone via USB.");
                    return;
                }
                if !mirror_active {
                    this.state.toast_manager.push_info("Mirror paused. Click 'Start' to activate live touch stream.");
                    return;
                }
                let (ox, oy, w, h) = MOBILE_SCREEN_BOUNDS
                    .get_or_init(|| std::sync::RwLock::new(None))
                    .read()
                    .ok()
                    .and_then(|g| *g)
                    .unwrap_or((0.0, 0.0, 390.0, 844.0));

                let click_x: f32 = event.position.x.into();
                let click_y: f32 = event.position.y.into();

                let local_end_x = (click_x - ox).clamp(0.0, w);
                let local_end_y = (click_y - oy).clamp(0.0, h);

                if let Ok(mut r) = MOBILE_TOUCH_RIPPLE.get_or_init(|| std::sync::RwLock::new(None)).write() {
                    *r = Some((local_end_x, local_end_y, std::time::Instant::now()));
                }

                let start_info = TOUCH_START_POS
                    .get_or_init(|| std::sync::RwLock::new(None))
                    .write()
                    .ok()
                    .and_then(|mut g| g.take());

                if let Some((start_local_x, start_local_y, start_time)) = start_info {
                    let dx = local_end_x as f64 - start_local_x;
                    let dy = local_end_y as f64 - start_local_y;
                    let local_dist = (dx * dx + dy * dy).sqrt();
                    let elapsed = start_time.elapsed().as_secs_f64();

                    let aspect = 414.0 / 896.0;
                    let (disp_w, disp_h, offset_x, offset_y) = if w > 0.0 && h > 0.0 {
                        let c_aspect = w as f64 / h as f64;
                        if c_aspect > aspect {
                            let dw = h as f64 * aspect;
                            (dw, h as f64, (w as f64 - dw) / 2.0, 0.0)
                        } else {
                            let dh = w as f64 / aspect;
                            (w as f64, dh, 0.0, (h as f64 - dh) / 2.0)
                        }
                    } else {
                        (390.0, 844.0, 0.0, 0.0)
                    };

                    let norm_start_x = if disp_w > 0.0 { ((start_local_x - offset_x) / disp_w).clamp(0.0, 1.0) } else { 0.0 };
                    let norm_start_y = if disp_h > 0.0 { ((start_local_y - offset_y) / disp_h).clamp(0.0, 1.0) } else { 0.0 };
                    let norm_end_x = if disp_w > 0.0 { ((local_end_x as f64 - offset_x) / disp_w).clamp(0.0, 1.0) } else { 0.0 };
                    let norm_end_y = if disp_h > 0.0 { ((local_end_y as f64 - offset_y) / disp_h).clamp(0.0, 1.0) } else { 0.0 };

                    let pt_end_x = norm_end_x * 414.0;
                    let pt_end_y = norm_end_y * 896.0;

                    if local_dist < 15.0 || (elapsed < 0.28 && local_dist < 32.0) {
                        // Tap
                        crate::panels::apex::send_device_tap_background(u.clone(), norm_end_x, norm_end_y);
                        this.state.toast_manager.push_info(&format!("Tap at ({:.0}, {:.0})", pt_end_x, pt_end_y));
                    } else {
                        // Swipe / Drag gesture
                        let duration = elapsed.clamp(0.12, 0.55);
                        crate::panels::apex::send_device_swipe_background(
                            u.clone(),
                            norm_start_x,
                            norm_start_y,
                            norm_end_x,
                            norm_end_y,
                            duration,
                        );
                        this.state.toast_manager.push_info(&format!(
                            "Swipe ({:.0},{:.0}) -> ({:.0},{:.0})",
                            norm_start_x * 414.0, norm_start_y * 896.0, pt_end_x, pt_end_y
                        ));
                    }
                    cx.notify();
                }
            }
        }))
        .on_scroll_wheel(cx.listener({
            let u = udid_scroll.clone();
            move |_this, event: &ScrollWheelEvent, _window, cx| {
                if !has_device || !mirror_active {
                    return;
                }
                let dy: f32 = match event.delta {
                    ScrollDelta::Lines(d) => -d.y * 30.0,
                    ScrollDelta::Pixels(d) => {
                        let p: f32 = d.y.into();
                        -p
                    }
                };
                crate::panels::apex::send_device_scroll_background(u.clone(), dy);
                cx.notify();
            }
        }))
        // Screen Canvas to accurately obtain window layout bounds
        .child(
            canvas(
                |bounds, _window, _cx| {
                    let ox: f32 = bounds.origin.x.into();
                    let oy: f32 = bounds.origin.y.into();
                    let w: f32 = bounds.size.width.into();
                    let h: f32 = bounds.size.height.into();
                    if let Ok(mut g) = MOBILE_SCREEN_BOUNDS.get_or_init(|| std::sync::RwLock::new(None)).write() {
                        *g = Some((ox, oy, w, h));
                    }
                },
                |_bounds, _, _window, _cx| {},
            )
            .size_full()
            .absolute()
            .inset_0()
        )
        .child({
            if has_device && mirror_active {
                let live_frame = crate::panels::apex::get_live_screen_frame();
                if let Some(frame) = live_frame {
                    div()
                        .relative()
                        .size_full()
                        .child(
                            img(crate::panels::live_frame::painted(frame))
                                .size_full()
                                .object_fit(ObjectFit::Contain)
                        )
                        // Dynamic Island Notch at top
                        .child(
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
                                        .child(
                                            div()
                                                .w(px(6.0))
                                                .h(px(6.0))
                                                .rounded_full()
                                                .bg(rgb(0x0a101f))
                                                .border_1()
                                                .border_color(rgb(0x1c2b45)),
                                        )
                                        .child(
                                            div()
                                                .w(px(28.0))
                                                .h(px(2.5))
                                                .rounded_full()
                                                .bg(rgb(0x1a1d28)),
                                        )
                                        .child(
                                            div()
                                                .w(px(5.0))
                                                .h(px(5.0))
                                                .rounded_full()
                                                .bg(rgb(0x0c1322)),
                                        ),
                                ),
                        )
                        // Touch Ripple Feedback
                        .children({
                            let rip = MOBILE_TOUCH_RIPPLE
                                .get_or_init(|| std::sync::RwLock::new(None))
                                .read()
                                .ok()
                                .and_then(|g| *g);
                            if let Some((tx, ty, instant)) = rip {
                                let elapsed_ms = instant.elapsed().as_millis();
                                if elapsed_ms < 350 {
                                    let radius = (12.0f32 + (elapsed_ms as f32 * 0.03f32)).min(22.0f32);
                                    Some(
                                        div()
                                            .absolute()
                                            .left(px(tx - radius))
                                            .top(px(ty - radius))
                                            .w(px(radius * 2.0))
                                            .h(px(radius * 2.0))
                                            .rounded_full()
                                            .border_2()
                                            .border_color(rgba(0x38bdf8dd))
                                            .bg(rgba(0x38bdf833))
                                            .shadow_lg(),
                                    )
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        })
                        // Interactive Bottom Home Bar Indicator (iPhone Mirroring UX)
                        .child(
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
                                        .on_mouse_down(MouseButton::Left, cx.listener({
                                            let u = udid_home.clone();
                                            move |this, _e, _w, cx| {
                                                crate::panels::apex::send_device_hardware_button_background(u.clone(), "home");
                                                this.state.toast_manager.push_info("Home Screen Gesture Sent");
                                                cx.notify();
                                            }
                                        }))
                                )
                        )
                } else {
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
                                .child("Connecting to iPhone USB Stream...")
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child("Frames are decoded in memory; no frame rate is measured")
                        )
                }
            } else if has_device && !mirror_active {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .size_full()
                    .gap_3()
                    .p_4()
                    .bg(rgb(0x0a0d14))
                    .child(
                        div()
                            .p_3()
                            .rounded_full()
                            .bg(rgb(0x131d2e))
                            .border_1()
                            .border_color(rgb(0x1d4ed8))
                            .child(icon_14(IconName::Smartphone, rgb(0x60a5fa)))
                    )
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
                                    .child(dev_name.to_string())
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x94a3b8))
                                    .child(format!("iOS {dev_ios} • USB Connected"))
                            )
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .px_4()
                                    .py_1p5()
                                    .rounded(px(6.0))
                                    .bg(rgb(0x007acc))
                                    .hover(|s| s.bg(rgb(0x0066aa)))
                                    .cursor_pointer()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xffffff))
                                    .child("▶ Start Live Mirror")
                                    .on_mouse_down(MouseButton::Left, cx.listener({
                                        let udid = dev_udid.to_string();
                                        move |this, _e, _w, cx| {
                                            crate::panels::apex::start_screen_mirror_background(udid.clone());
                                            this.state.toast_manager.push_info("Screen mirror started");
                                            cx.notify();
                                        }
                                    }))
                            )
                            .child(
                                // Real CoreDevice protocol (usbmux -> RSD tunnel ->
                                // DisplayService -> HEVC/RTP, pure Rust via the
                                // `idevice` crate) instead of the go-ios MJPEG
                                // screenshot-stream above. Real video + modern HID
                                // taps for iOS 17+, but opens in its own `mpv`
                                // window rather than rendering inline here — see
                                // domain::mobile::coredevice::mirror_core.
                                div()
                                    .px_4()
                                    .py_1p5()
                                    .rounded(px(6.0))
                                    .bg(rgb(0x7c3aed))
                                    .hover(|s| s.bg(rgb(0x6d28d9)))
                                    .cursor_pointer()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xffffff))
                                    .child("⚡ CoreDevice Mirror (iOS 17+)")
                                    .on_mouse_down(MouseButton::Left, cx.listener({
                                        let udid = dev_udid.to_string();
                                        move |this, _e, _w, cx| {
                                            crate::panels::apex::start_coredevice_mirror_background(udid.clone());
                                            this.state.toast_manager.push_info("CoreDevice mirror starting — opens in an mpv window");
                                            cx.notify();
                                        }
                                    }))
                            )
                    )
            } else {
                // GENUINE OFFLINE DISCONNECTED OLED DISPLAY
                //
                // "No device" used to mean only "no USB cable", which read as
                // broken on a Mac with Xcode installed and simulators running.
                // The simulator list lives in the engine's `sim_devices`,
                // which is deliberately Tauri-free so this build can see it.
                let sims = ::engine::domain::mobile::sim_devices::list();
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .size_full()
                    .gap_3()
                    .p_4()
                    .bg(rgb(0x07090e))
                    .child(
                        div()
                            .p_3()
                            .rounded_full()
                            .bg(rgb(0x1c1317))
                            .border_1()
                            .border_color(rgb(0x5c1d24))
                            .child(icon_14(IconName::Smartphone, rgb(0xf87171)))
                    )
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
                                    .child("NO DEVICE DETECTED")
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.text_subtle)
                                    .text_center()
                                    .child(if sims.is_empty() {
                                        "Connect iPhone via USB cable to mirror".to_string()
                                    } else {
                                        // There is no physical device, but the
                                        // machine has simulators — saying only
                                        // "connect a cable" was why this looked
                                        // broken on a Mac with Xcode installed.
                                        format!(
                                            "No USB device. {} simulator(s) available:",
                                            sims.len()
                                        )
                                    })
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
                            }))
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
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, _w, cx| {
                                crate::panels::apex::trigger_device_refresh();
                                this.state.toast_manager.push_info("Scanning USB mux for connected iOS devices...");
                                cx.notify();
                            }))
                    )
            }
        })
}
