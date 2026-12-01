use super::*;

// ─────────────────────────────────────────────────────────────────────────────
pub(super) fn render_android_emulator(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let avd_label = if !state.devices.android_avds_loaded {
        "AVDs not loaded".to_string()
    } else if state.devices.android_avds.is_empty() {
        "No AVDs found".to_string()
    } else {
        state.devices.selected_avd.clone()
    };
    let emulator_count = state
        .logcat
        .devices
        .iter()
        .filter(|d| d.id.starts_with("emulator-"))
        .count();
    let status_text = match emulator_count {
        0 => "No emulator connected".to_string(),
        1 => "1 emulator connected".to_string(),
        n => format!("{n} emulators connected"),
    };
    let status_color = if emulator_count > 0 {
        rgb(0x22c55e)
    } else {
        theme.text_muted
    };

    div()
        .flex()
        .flex_col()
        .flex_1()
        .gap_2p5()
        // Top Toolbar: AVD Select | Launch | Refresh | Kill | Status
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1p5()
                // AVD Selector
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(avd_label)                        .children(
                            (state.devices.android_avds.len() > 1)
                                .then(|| icon_12(IconName::ChevronDown, theme.text_subtle)),
                        )
                        .children(
                            (state.devices.android_avds.len() > 1)
                                .then_some(div().cursor_pointer().on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        let avds = this.state.devices.android_avds.clone();
                                        if !avds.is_empty() {
                                            let idx = avds
                                                .iter()
                                                .position(|a| a == &this.state.devices.selected_avd)
                                                .unwrap_or(0);
                                            this.state.devices.selected_avd =
                                                avds[(idx + 1) % avds.len()].clone();
                                        }
                                        cx.notify();
                                    }),
                                )),
                        ),
                )
                // ▶ Launch Button
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .px_2p5()
                        .py_1()
                        .rounded(px(3.0))
                        .bg(rgb(0x007acc))
                        .hover(|s| s.bg(rgb(0x0066aa)))
                        .cursor_pointer()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, _w, cx| {
                            if this.state.devices.selected_avd.is_empty() {
                                this.state
                                    .toast_manager
                                    .push_warning("No AVD selected: press Refresh to list available AVDs");
                                cx.notify();
                                return;
                            }
                            let cmd = format!(
                                "emulator -avd {} -netdelay none -netspeed full",
                                this.state.devices.selected_avd
                            );
                            this.state.toast_manager.push_info(&format!(
                                "Launching {} in the terminal",
                                this.state.devices.selected_avd
                            ));
                            this.execute_terminal_command(&cmd);
                            cx.notify();
                        }))
                        .child(icon_12(IconName::Play, rgb(0xffffff)))
                        .child("Launch AVD")
                )
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .hover(|s| s.bg(theme.bg_hover))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, _w, cx| {
                            this.state.refresh_android_avds();
                            this.state.logcat.refresh_devices();
                            let n = this.state.devices.android_avds.len();
                            this.state.toast_manager.push_info(&format!(
                                "{n} AVD(s) found, {} adb device(s)",
                                this.state.logcat.devices.len()
                            ));
                            cx.notify();
                        }))
                        .child("Refresh")
                )
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .hover(|s| s.bg(theme.bg_hover))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, _w, cx| {
                            if this.state.logcat.devices.iter().any(|d| d.id.starts_with("emulator-")) {
                                this.execute_terminal_command("adb emu kill");
                                this.state.toast_manager.push_info("Sent adb emu kill");
                            } else {
                                this.state
                                    .toast_manager
                                    .push_warning("No running emulator to stop");
                            }
                            cx.notify();
                        }))
                        .child("Stop")
                )
                // Status Pill
                .child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(if emulator_count > 0 { rgba(0x22c55e18) } else { theme.bg_raised })
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(status_color)
                        .child(format!("● {status_text}"))
                )
        )
        // Center: Android Screen Chassis with Side Hardware Controls
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .flex_1()
                .gap_3()
                .p_2()
                // Phone Glass Chassis
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .w(px(250.0))
                        .h(px(460.0))
                        .rounded(px(28.0))
                        .bg(rgb(0x0c0d12))
                        .border_2()
                        .border_color(rgb(0x2a2c36))
                        .shadow_lg()
                        .p_2p5()
                        // Android Status Bar: host clock | connection
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .px_2()
                                .h(px(22.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xffffff))
                                        .child(chrono::Local::now().format("%H:%M").to_string())
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1()
                                        .text_xs()
                                        .text_color(rgb(0x888888))
                                        .child(if emulator_count > 0 {
                                            "adb"
                                        } else {
                                            "no device"
                                        })
                                )
                        )
                        // Live Android Display Canvas
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .flex_1()
                                .rounded(px(16.0))
                                .bg(rgb(0x13151c))
                                .border_1()
                                .border_color(rgb(0x1e222e))
                                .p_3()
                                .gap_3()
                                .child(
                                    div()
                                        .w(px(48.0))
                                        .h(px(48.0))
                                        .rounded(px(14.0))
                                        .bg(rgb(0x007acc))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icon_14(IconName::Play, rgb(0xffffff)))
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xffffff))
                                        .child(
                                            if emulator_count > 0 {
                                                "Emulator attached"
                                            } else {
                                                "No emulator attached"
                                            },
                                        )
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .text_center()
                                        .child("Screen mirroring is not wired; use adb screencap from the terminal")
                                )
                        )
                        // Bottom Navigation Bar: Back ◀ | Home ● | Recents ■
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_around()
                                .h(px(28.0))
                                .text_color(rgb(0x888888))
                                .text_xs()
                                .child("◀")
                                .child("●")
                                .child("■")
                        )
                )
                // Side Hardware Action Buttons
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_1p5()
                        .rounded(px(6.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .children([
                            ("Power", IconName::Zap, "26"),
                            ("Vol +", IconName::Plus, "24"),
                            ("Vol -", IconName::Minus, "25"),
                            ("Back", IconName::ChevronLeft, "4"),
                        ].into_iter().map(|(label, icon, keyevent)| {
                            let keyevent = keyevent.to_string();
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_0p5()
                                .p_1p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _e, _w, cx| {
                                    let dev = this.state.logcat.device.clone();
                                    if dev.is_empty() {
                                        this.state.toast_manager.push_warning("No adb device selected");
                                        cx.notify();
                                        return;
                                    }
                                    this.execute_terminal_command(&format!(
                                        "adb -s {dev} shell input keyevent {keyevent}"
                                    ));
                                    cx.notify();
                                }))
                                .child(icon_12(icon, theme.text_muted))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child(label)
                                )
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_0p5()
                                .p_1p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, _w, cx| {
                                    let dev = this.state.logcat.device.clone();
                                    if dev.is_empty() {
                                        this.state.toast_manager.push_warning("No adb device selected");
                                        cx.notify();
                                        return;
                                    }
                                    let out = if this.state.workspace.is_open {
                                        this.state
                                            .workspace.root
                                            .join("adb-screenshot.png")
                                            .to_string_lossy()
                                            .to_string()
                                    } else {
                                        "adb-screenshot.png".to_string()
                                    };
                                    this.execute_terminal_command(&format!(
                                        "adb -s {dev} exec-out screencap -p > \"{out}\""
                                    ));
                                    cx.notify();
                                }))
                                .child(icon_12(IconName::Camera, theme.text_muted))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child("Capture")
                                )
                        )
                )
        )
}



// ─────────────────────────────────────────────────────────────────────────────
// 4. MOBILE TOOLCHAIN (MobileToolchainPanel.tsx Parity)
