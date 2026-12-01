use super::*;

pub fn render_physical_device_mirror(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;

    let (connected_dev, is_scanning, mirror_active, last_touch, fg_app) = {
        let a = get_apex_state().lock().unwrap_or_else(|e| e.into_inner());
        let dev = a.connected_devices.first().cloned();
        (
            dev,
            a.is_scanning_devices,
            a.mirror_active,
            a.last_touch_coords,
            a.active_foreground_app.clone(),
        )
    };

    let (dev_name, dev_model, dev_udid, dev_ios, _dev_conn, has_device) = match connected_dev {
        Some(d) => (d.name, d.model, d.udid, d.ios_version, d.connection, true),
        None => (
            "No Device Detected".to_string(),
            "iOS Device".to_string(),
            "".to_string(),
            "".to_string(),
            "USB Unplugged".to_string(),
            false,
        ),
    };

    let is_device_mirror_focused =
        state.layout.focused == crate::domain::layout::FocusedPanel::DeviceMirror;
    let udid_home = dev_udid.clone();
    let udid_switcher = dev_udid.clone();
    let udid_lock = dev_udid.clone();
    let udid_volup = dev_udid.clone();
    let udid_voldown = dev_udid.clone();
    let udid_shot = dev_udid.clone();
    let udid_inspect = dev_udid.clone();

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_1p5()
        .gap_1p5()
        .bg(theme.bg_sidebar)
        // ── 1. Top Unified Stream & Device Bar ──
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .h(px(28.0))
                .px_2()
                .rounded(px(6.0))
                .bg(rgb(0x131722))
                .border_1()
                .border_color(rgb(0x23293a))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded_full()
                                .bg(if !has_device {
                                    rgb(0xef4444)
                                } else if mirror_active {
                                    rgb(0x22c55e)
                                } else {
                                    rgb(0xeab308)
                                })
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if has_device { rgb(0xffffff) } else { rgb(0xf87171) })
                                .child(if has_device {
                                    dev_name.clone()
                                } else {
                                    "OFFLINE".to_string()
                                })
                        )
                        .children(has_device.then(|| {
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(rgb(0x1e293b))
                                .text_xs()
                                .text_color(rgb(0x38bdf8))
                                .child(format!("iOS {dev_ios}"))
                        }))
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(if !has_device {
                                    rgb(0x1a2030)
                                } else if mirror_active {
                                    rgb(0x7f1d1d)
                                } else {
                                    rgb(0x007acc)
                                })
                                .hover(|s| s.bg(if !has_device {
                                    rgb(0x252e46)
                                } else if mirror_active {
                                    rgb(0x991b1b)
                                } else {
                                    rgb(0x0066aa)
                                }))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .cursor_pointer()
                                .child(if !has_device {
                                    if is_scanning { "Scanning..." } else { "Scan" }
                                } else if mirror_active {
                                    "Stop"
                                } else {
                                    "▶ Start"
                                })
                                .on_mouse_down(MouseButton::Left, cx.listener({
                                    let udid = dev_udid.clone();
                                    move |this, _e, _w, cx| {
                                        if !has_device {
                                            crate::panels::apex::trigger_device_refresh();
                                            this.state.toast_manager.push_info("Scanning USB bus for iOS devices...");
                                        } else if mirror_active {
                                            crate::panels::apex::stop_screen_mirror_background();
                                            this.state.toast_manager.push_info("Screen mirror paused");
                                        } else {
                                            crate::panels::apex::start_screen_mirror_background(udid.clone());
                                            this.state.toast_manager.push_info("Screen mirror started");
                                        }
                                        cx.notify();
                                    }
                                }))
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(if has_device { rgb(0x1e293b) } else { rgb(0x131722) })
                                .border_1()
                                .border_color(if has_device { rgb(0x334155) } else { rgb(0x1e2436) })
                                .hover(|s| s.bg(rgb(0x273449)))
                                .cursor_pointer()
                                .text_xs()
                                .text_color(if has_device { rgb(0x38bdf8) } else { rgb(0x64748b) })
                                .child("Pair")
                                .on_mouse_down(MouseButton::Left, cx.listener({
                                    let u = dev_udid.clone();
                                    move |this, _e, _w, cx| {
                                        if !has_device {
                                            this.state.toast_manager.push_info("Connect iPhone via USB first");
                                            return;
                                        }
                                        crate::panels::apex::pair_and_mount_device_background(u.clone());
                                        this.state.toast_manager.push_info("Verifying pairing certificate & trust with iPhone...");
                                        cx.notify();
                                    }
                                }))
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(if has_device { rgb(0x164e63) } else { rgb(0x131722) })
                                .border_1()
                                .border_color(if has_device { rgb(0x0e7490) } else { rgb(0x1e2436) })
                                .hover(|s| s.bg(rgb(0x155e75)))
                                .cursor_pointer()
                                .text_xs()
                                .text_color(if has_device { rgb(0x67e8f9) } else { rgb(0x64748b) })
                                .child("Tunnel")
                                .on_mouse_down(MouseButton::Left, cx.listener({
                                    let u = dev_udid.clone();
                                    move |this, _e, _w, cx| {
                                        if !has_device {
                                            this.state.toast_manager.push_info("Connect iPhone via USB first");
                                            return;
                                        }
                                        crate::panels::apex::restart_device_tunnel_background(u.clone());
                                        this.state.toast_manager.push_info("Resetting & starting userspace USB tunnel (port 60105)...");
                                        cx.notify();
                                    }
                                }))
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(rgb(0x1e293b))
                                .border_1()
                                .border_color(rgb(0x38bdf8))
                                .hover(|s| s.bg(rgb(0x334155)))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x38bdf8))
                                .cursor_pointer()
                                .child("⤢ Pop-out")
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _e, _w, cx| {
                                    if let Ok(exe) = std::env::current_exe() {
                                        let mut cmd = std::process::Command::new(&exe);
                                        cmd.arg("--device-window");
                                        cmd.stdin(std::process::Stdio::null())
                                            .stdout(std::process::Stdio::null())
                                            .stderr(std::process::Stdio::null());
                                        let _ = cmd.spawn();
                                        this.state.toast_manager.push_info("Device window launched (draggable, movable & resizable)");
                                        cx.notify();
                                    }
                                }))
                        )
                )
        )
        // ── 2. Center Responsive iPhone Display Chassis (Eats the Panel) ──
        .child(render_physical_iphone_xr_chassis(
            state,
            &Chassis {
                udid: &dev_udid,
                name: &dev_name,
                ios: &dev_ios,
                has_device,
                mirror_active,
            },
            cx,
        ))
        // ── 3. Bottom Unified Action & Input Bar ──
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .h(px(28.0))
                .px_1p5()
                .rounded(px(6.0))
                .bg(rgb(0x131722))
                .border_1()
                .border_color(rgb(0x23293a))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(rgb(0x1e2436))
                                .border_1()
                                .border_color(rgb(0x2e364f))
                                .hover(|s| s.bg(rgb(0x2a334c)))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(0xffffff))
                                .child("Home")
                                .on_mouse_down(MouseButton::Left, cx.listener({
                                    let u = udid_home.clone();
                                    move |this, _e, _w, cx| {
                                        if !has_device {
                                            this.state.toast_manager.push_info("Connect an iPhone via USB to interact");
                                            return;
                                        }
                                        crate::panels::apex::send_device_hardware_button_background(u.clone(), "home");
                                        this.state.toast_manager.push_info("Home dispatched to iOS device");
                                        cx.notify();
                                    }
                                }))
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(rgb(0x1e2436))
                                .border_1()
                                .border_color(rgb(0x2e364f))
                                .hover(|s| s.bg(rgb(0x2a334c)))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(0xffffff))
                                .child("Apps")
                                .on_mouse_down(MouseButton::Left, cx.listener({
                                    let u = udid_switcher.clone();
                                    move |this, _e, _w, cx| {
                                        if !has_device {
                                            this.state.toast_manager.push_info("Connect an iPhone via USB to interact");
                                            return;
                                        }
                                        crate::panels::apex::send_device_swipe_background(u.clone(), 414.0, 1750.0, 414.0, 1050.0, 0.42);
                                        this.state.toast_manager.push_info("App Switcher gesture sent");
                                        cx.notify();
                                    }
                                }))
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(rgb(0x1e2436))
                                .border_1()
                                .border_color(rgb(0x2e364f))
                                .hover(|s| s.bg(rgb(0x2a334c)))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(0xffffff))
                                .child("Lock")
                                .on_mouse_down(MouseButton::Left, cx.listener({
                                    let u = udid_lock.clone();
                                    move |this, _e, _w, cx| {
                                        if !has_device {
                                            this.state.toast_manager.push_info("Connect an iPhone via USB to interact");
                                            return;
                                        }
                                        crate::panels::apex::send_device_hardware_button_background(u.clone(), "lock");
                                        this.state.toast_manager.push_info("Lock / Wake dispatched to iOS device");
                                        cx.notify();
                                    }
                                }))
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(rgb(0x1e2436))
                                .border_1()
                                .border_color(rgb(0x2e364f))
                                .hover(|s| s.bg(rgb(0x2a334c)))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x94a3b8))
                                .child("−")
                                .on_mouse_down(MouseButton::Left, cx.listener({
                                    let u = udid_voldown.clone();
                                    move |this, _e, _w, cx| {
                                        if !has_device {
                                            this.state.toast_manager.push_info("Connect an iPhone via USB");
                                            return;
                                        }
                                        crate::panels::apex::send_device_hardware_button_background(u.clone(), "volumeDown");
                                        this.state.toast_manager.push_info("Volume Down sent");
                                        cx.notify();
                                    }
                                }))
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(rgb(0x1e2436))
                                .border_1()
                                .border_color(rgb(0x2e364f))
                                .hover(|s| s.bg(rgb(0x2a334c)))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x94a3b8))
                                .child("+")
                                .on_mouse_down(MouseButton::Left, cx.listener({
                                    let u = udid_volup.clone();
                                    move |this, _e, _w, cx| {
                                        if !has_device {
                                            this.state.toast_manager.push_info("Connect an iPhone via USB");
                                            return;
                                        }
                                        crate::panels::apex::send_device_hardware_button_background(u.clone(), "volumeUp");
                                        this.state.toast_manager.push_info("Volume Up sent");
                                        cx.notify();
                                    }
                                }))
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(rgb(0x007acc))
                                .hover(|s| s.bg(rgb(0x0062a3)))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .child("Snap")
                                .on_mouse_down(MouseButton::Left, cx.listener({
                                    let u = udid_shot.clone();
                                    move |this, _e, _w, cx| {
                                        if !has_device {
                                            this.state.toast_manager.push_info("Connect an iPhone via USB");
                                            return;
                                        }
                                        crate::panels::apex::capture_device_screenshot_background(u.clone());
                                        this.state.toast_manager.push_info("Capturing screenshot from iOS device...");
                                        cx.notify();
                                    }
                                }))
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(rgb(0x272b3c))
                                .hover(|s| s.bg(rgb(0x353a4f)))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(0x94a3b8))
                                .child("WDA")
                                .on_mouse_down(MouseButton::Left, cx.listener({
                                    let u = udid_inspect.clone();
                                    move |this, _e, _w, cx| {
                                        if !has_device {
                                            this.state.toast_manager.push_info("Connect an iPhone via USB");
                                            return;
                                        }
                                        crate::panels::apex::inspect_wda_ui_hierarchy_background(u.clone());
                                        this.state.toast_manager.push_info("Inspecting UI view hierarchy via Appium WDA...");
                                        cx.notify();
                                    }
                                }))
                        )
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(rgb(0x1e293b))
                                .hover(|s| s.bg(rgb(0x334155)))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x38bdf8))
                                .child("📋 Paste")
                                .on_mouse_down(MouseButton::Left, cx.listener({
                                    let u = dev_udid.clone();
                                    move |this, _e, _w, cx| {
                                        if !has_device {
                                            this.state.toast_manager.push_info("Connect an iPhone via USB");
                                            return;
                                        }
                                        if let Some(item) = cx.read_from_clipboard() {
                                            if let Some(text) = item.text() {
                                                crate::panels::apex::paste_clipboard_to_device_background(u.clone(), text.clone());
                                                crate::panels::apex::send_device_text_background(u.clone(), text);
                                                this.state.toast_manager.push_success("Clipboard pasted to iOS device");
                                            }
                                        }
                                        cx.notify();
                                    }
                                }))
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(if is_device_mirror_focused { rgb(0x0f291e) } else { rgb(0x161b26) })
                                .border_1()
                                .border_color(if is_device_mirror_focused { rgb(0x166534) } else { rgb(0x23293a) })
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, window, cx| {
                                    this.state.layout.focused = crate::domain::layout::FocusedPanel::DeviceMirror;
                                    window.focus(&this.focus_handle, cx);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .w(px(6.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(if is_device_mirror_focused { rgb(0x22c55e) } else { rgb(0x64748b) })
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if is_device_mirror_focused { rgb(0x4ade80) } else { rgb(0x94a3b8) })
                                        .child(if is_device_mirror_focused { "⌨ Active" } else { "⌨ Type" })
                                )
                        )
                )
        )
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. GENUINE ANDROID EMULATOR (EmulatorPanel.tsx & AndroidEmulatorDisplay.tsx)
