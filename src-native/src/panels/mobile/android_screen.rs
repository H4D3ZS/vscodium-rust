use super::*;

pub(super) fn android_chassis(emulator_count: usize, theme: &Th) -> impl IntoElement {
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
                        .child(chrono::Local::now().format("%H:%M").to_string()),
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
                        }),
                ),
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
                        .child(icon_14(IconName::Play, rgb(0xffffff))),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .child(if emulator_count > 0 {
                            "Emulator attached"
                        } else {
                            "No emulator attached"
                        }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .text_center()
                        .child(
                            "Screen mirroring is not wired; use adb screencap from the terminal",
                        ),
                ),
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
                .child("■"),
        )
}

pub(super) fn android_side_buttons(theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_1p5()
        .rounded(px(6.0))
        .bg(theme.bg_raised)
        .border_1()
        .border_color(theme.border_subtle)
        .children(
            [
                ("Power", IconName::Zap, "26"),
                ("Vol +", IconName::Plus, "24"),
                ("Vol -", IconName::Minus, "25"),
                ("Back", IconName::ChevronLeft, "4"),
            ]
            .into_iter()
            .map(|(label, icon, keyevent)| {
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
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            let dev = this.state.logcat.device.clone();
                            if dev.is_empty() {
                                this.state
                                    .toast_manager
                                    .push_warning("No adb device selected");
                                cx.notify();
                                return;
                            }
                            this.execute_terminal_command(&format!(
                                "adb -s {dev} shell input keyevent {keyevent}"
                            ));
                            cx.notify();
                        }),
                    )
                    .child(icon_12(icon, theme.text_muted))
                    .child(div().text_xs().text_color(theme.text_subtle).child(label))
            }),
        )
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
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        let dev = this.state.logcat.device.clone();
                        if dev.is_empty() {
                            this.state
                                .toast_manager
                                .push_warning("No adb device selected");
                            cx.notify();
                            return;
                        }
                        let out = if this.state.workspace.is_open {
                            this.state
                                .workspace
                                .root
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
                    }),
                )
                .child(icon_12(IconName::Camera, theme.text_muted))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("Capture"),
                ),
        )
}
