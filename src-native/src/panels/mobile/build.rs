use super::*;

// ─────────────────────────────────────────────────────────────────────────────
pub(super) fn render_mobile_build(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let mb = &state.devices.mobile_build;
    let detected = mb.detected.clone();
    let is_building = mb.is_building;
    let dev_running = mb.dev_server_running;

    // A small selectable pill (the caller attaches the click handler). `on`
    // highlights it as the active choice.
    let pill = |label: &str, on: bool| {
        div()
            .px_2p5()
            .py_1()
            .rounded(px(5.0))
            .cursor_pointer()
            .text_xs()
            .bg(if on { theme.accent } else { theme.bg_raised })
            .text_color(if on { rgb(0xffffff) } else { theme.text_muted })
            .hover(move |s| s.bg(if on { theme.accent } else { theme.bg_hover }))
            .child(label.to_string())
    };

    div()
        .flex()
        .flex_col()
        .gap_2p5()
        .size_full()
        // Header + refresh-detection
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(icon_14(IconName::Package, theme.accent))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("Cross-Platform Build"),
                        ),
                )
                .child(
                    div()
                        .p_1()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                this.state.refresh_mobile_framework();
                                cx.notify();
                            }),
                        )
                        .child(icon_14(IconName::RefreshCw, theme.text_subtle)),
                ),
        )
        // Detected framework
        .child(
            div()
                .px_2()
                .py_1p5()
                .rounded(px(5.0))
                .bg(theme.bg_editor)
                .border_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .text_color(if detected.is_some() {
                    theme.text_primary
                } else {
                    theme.text_subtle
                })
                .child(match &detected {
                    Some(f) => format!("Detected: {f}"),
                    None => {
                        "No Flutter / React Native / KMP / Xamarin / Cordova project in this folder"
                            .to_string()
                    }
                }),
        )
        // Platform + profile toggles
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(pill("iOS", mb.target_ios).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.state.devices.mobile_build.target_ios = true;
                        cx.notify();
                    }),
                ))
                .child(pill("Android", !mb.target_ios).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.state.devices.mobile_build.target_ios = false;
                        cx.notify();
                    }),
                ))
                .child(div().flex_1())
                .child(pill("Debug", !mb.release).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.state.devices.mobile_build.release = false;
                        cx.notify();
                    }),
                ))
                .child(pill("Release", mb.release).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.state.devices.mobile_build.release = true;
                        cx.notify();
                    }),
                )),
        )
        // Build / Run / Dev-server actions
        .child(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap_1p5()
                        .h(px(28.0))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .bg(if is_building {
                            theme.bg_raised
                        } else {
                            theme.accent
                        })
                        .hover(|s| {
                            s.bg(if is_building {
                                theme.bg_raised
                            } else {
                                theme.accent_hover
                            })
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, window, cx| {
                                this.start_mobile_build(false, window, cx);
                            }),
                        )
                        .child(icon_12(IconName::Package, rgb(0xffffff)))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(0xffffff))
                                .child(if is_building { "Building…" } else { "Build" }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap_1p5()
                        .h(px(28.0))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .bg(theme.bg_raised)
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, window, cx| {
                                this.start_mobile_build(true, window, cx);
                            }),
                        )
                        .child(icon_12(IconName::Play, theme.status_green))
                        .child(div().text_xs().text_color(theme.text_primary).child("Run")),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap_1p5()
                        .px_2p5()
                        .h(px(28.0))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .bg(theme.bg_raised)
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                this.toggle_mobile_dev_server(cx);
                            }),
                        )
                        .child(icon_12(
                            IconName::Zap,
                            if dev_running {
                                theme.status_green
                            } else {
                                theme.text_subtle
                            },
                        ))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(if dev_running { "Stop Metro" } else { "Metro" }),
                        ),
                ),
        )
        // Cloud build (GitHub Actions — no Mac)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap_1p5()
                .h(px(28.0))
                .rounded(px(5.0))
                .cursor_pointer()
                .bg(theme.bg_raised)
                .border_1()
                .border_color(theme.accent)
                .hover(|s| s.bg(theme.bg_hover))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, window, cx| {
                        this.start_cloud_build(window, cx);
                    }),
                )
                .child(icon_12(IconName::Zap, theme.accent))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.accent)
                        .child("Cloud Build iOS (GitHub Actions — no Mac)"),
                ),
        )
        // Last status line
        .child(
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child(mb.last_status.clone().unwrap_or_default()),
        )
        // Streamed build output
        .child(
            div()
                .id("mobile_build_log")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(120.0))
                .overflow_y_scroll()
                .p_2()
                .rounded(px(5.0))
                .bg(theme.bg_editor)
                .border_1()
                .border_color(theme.border_subtle)
                .children(mb.output.iter().map(|(line, is_err)| {
                    div()
                        .text_xs()
                        .text_color(if *is_err {
                            theme.status_red
                        } else {
                            theme.text_muted
                        })
                        .child(line.clone())
                })),
        )
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. PHYSICAL DEVICE MIRROR & INTERACTIVE CHASSIS (IPhoneMirrorPanel.tsx Parity)
