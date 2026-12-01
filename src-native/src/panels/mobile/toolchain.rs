use super::*;

// ─────────────────────────────────────────────────────────────────────────────
pub(super) fn render_mobile_toolchain(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;

    div()
        .flex()
        .flex_col()
        .flex_1()
        .gap_2p5()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(3.0))
                        .bg(rgb(0x007acc))
                        .hover(|s| s.bg(rgb(0x0066aa)))
                        .cursor_pointer()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                if std::path::Path::new("scripts/vphone-doctor.sh").exists() {
                                    this.execute_terminal_command(
                                        "bash ./scripts/vphone-doctor.sh",
                                    );
                                    this.state.layout.bottom_open = true;
                                } else {
                                    this.state.toast_manager.push_warning(
                                        "scripts/vphone-doctor.sh not found in this workspace",
                                    );
                                }
                                cx.notify();
                            }),
                        )
                        .child("Run vphone-doctor"),
                )
                .child(
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .hover(|s| s.bg(theme.bg_hover))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                clear_mobile_tool_cache();
                                this.state
                                    .toast_manager
                                    .push_info("Re-probing host toolchain paths");
                                cx.notify();
                            }),
                        )
                        .child("Re-check Paths"),
                ),
        )
        // Checklist Cards
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(6.0))
                .bg(theme.bg_raised)
                .border_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("HOST TOOLCHAIN PATHS & PREREQUISITES"),
                )
                .children(
                    {
                        let android_ok = std::env::var("ANDROID_HOME").is_ok()
                            || std::env::var("ANDROID_SDK_ROOT").is_ok();
                        let java_ok = cached_tool_on_path("java");
                        let go_ios_ok = ::engine::domain::sentinel::jbops::go_ios_path().is_some();
                        let zsign_ok = cached_tool_on_path("zsign") || cached_tool_on_path("ldid");
                        let cairn_ok = std::path::Path::new("Cairn").exists()
                            || std::path::Path::new("cairn").exists();
                        let wda_ok = std::path::Path::new("WebDriverAgentRunner.ipa").exists()
                            || std::path::Path::new("binaries/WebDriverAgentRunner.ipa").exists();
                        let usbmuxd_ok = {
                            #[cfg(windows)]
                            {
                                // iTunes or Apple Mobile Device Service provides usbmuxd on Windows
                                std::path::Path::new(
                                    r"C:\Program Files\Common Files\Apple\Mobile Device Support",
                                )
                                .exists()
                                    || cached_tool_on_path("idevice_id")
                            }
                            #[cfg(not(windows))]
                            {
                                cached_tool_on_path("usbmuxd") || cached_tool_on_path("idevice_id")
                            }
                        };
                        let pymobile_ok = cached_tool_on_path("pymobiledevice3")
                            || cached_tool_on_path("python3");

                        [
                            (
                                "Android SDK",
                                if android_ok {
                                    "ANDROID_HOME resolved"
                                } else {
                                    "ANDROID_HOME not set"
                                },
                                android_ok,
                            ),
                            (
                                "Java JDK",
                                if java_ok {
                                    "java found on PATH"
                                } else {
                                    "java not found"
                                },
                                java_ok,
                            ),
                            (
                                "go-ios",
                                if go_ios_ok {
                                    "USB multiplexer binary located"
                                } else {
                                    "ios binary not found (set GO_IOS_PATH or add to PATH)"
                                },
                                go_ios_ok,
                            ),
                            (
                                "zsign / ldid",
                                if zsign_ok {
                                    "Mach-O code-signing available"
                                } else {
                                    "Neither zsign nor ldid found on PATH"
                                },
                                zsign_ok,
                            ),
                            (
                                "Cairn Pentest Engine",
                                if cairn_ok {
                                    "Cairn directory detected"
                                } else {
                                    "Cairn/ directory not found in workspace"
                                },
                                cairn_ok,
                            ),
                            (
                                "WebDriverAgent (WDA)",
                                if wda_ok {
                                    "WebDriverAgentRunner.ipa located"
                                } else {
                                    "WDA .ipa not found in workspace root or binaries/"
                                },
                                wda_ok,
                            ),
                            (
                                "usbmuxd (USB Mux)",
                                if usbmuxd_ok {
                                    "USB multiplexer service detected"
                                } else {
                                    "Apple Mobile Device / usbmuxd not found"
                                },
                                usbmuxd_ok,
                            ),
                            (
                                "pymobiledevice3",
                                if pymobile_ok {
                                    "CoreDevice protocol engine available"
                                } else {
                                    "pymobiledevice3 not found (pip install pymobiledevice3)"
                                },
                                pymobile_ok,
                            ),
                        ]
                    }
                    .into_iter()
                    .map(|(name, status_text, ok)| {
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .py_1()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(if ok {
                                        icon_12(IconName::Check, rgb(0x22c55e)).into_any_element()
                                    } else {
                                        icon_12(IconName::X, rgb(0xef4444)).into_any_element()
                                    })
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.text_primary)
                                            .child(name),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if ok { theme.text_muted } else { rgb(0xef4444) })
                                    .child(status_text),
                            )
                    }),
                ),
        )
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. GRADLE TOOLS (GradleToolsPanel.tsx Parity)
