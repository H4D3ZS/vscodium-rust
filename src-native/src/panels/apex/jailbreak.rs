use super::*;

pub(super) fn render_jailbreak_tab(
    apex: &ApexState,
    theme: &crate::theme::Theme,
    console: &std::collections::VecDeque<String>,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let dev = apex.connected_devices.first().cloned();
    let (
        dev,
        is_scanning,
        tunnel_up,
        tunnel_reachable,
        tunnel_port,
        target_app_id,
        apps_list,
        frida_ready,
        go_ios_ready,
    ) = (
        dev,
        apex.is_scanning_devices,
        apex.tunnel_active,
        apex.tunnel_port_reachable,
        apex.tunnel_port,
        apex.target_app.clone(),
        apex.device_apps.clone(),
        apex.frida_available,
        apex.go_ios_available,
    );

    let dev_udid = dev.as_ref().map(|d| d.udid.clone()).unwrap_or_default();
    let target_app_id_str = target_app_id
        .clone()
        .unwrap_or_else(|| "com.apple.mobilesafari".to_string());

    let live_scans = [
        ("Enum Classes", "enum_classes", "enumerating loaded classes"),
        ("Trace ObjC", "trace_objc", "hooked method calls"),
        (
            "Keychain Snoop",
            "keychain_snoop",
            "SecItemCopyMatching tapped",
        ),
        (
            "OpenURL Hunter",
            "openurl_hunter",
            "deep-link / scheme hunter attached",
        ),
        ("SSL Unpin", "ssl_unpin", "pin bypass injected"),
    ];

    div()
        .flex()
        .flex_col()
        .gap_2p5()
        // ── Device card ──
        .child(jb_device_card(
            dev.clone(),
            is_scanning,
            tunnel_reachable,
            target_app_id.clone(),
            frida_ready,
            go_ios_ready,
            theme,
            cx,
        ))
        // ── Live Frida Scans & SSH controls ──
        .child(jb_actions_card(
            tunnel_up,
            tunnel_port,
            dev_udid.clone(),
            target_app_id_str.clone(),
            live_scans,
            theme,
            cx,
        ))
        // ── Device on-device apps ──
        .child(jb_apps_card(
            tunnel_port,
            apps_list,
            dev_udid.clone(),
            theme,
            cx,
        ))
        // ── Live console ──
        .child(jb_console_view(console, theme))
}

fn jb_console_view(console: &std::collections::VecDeque<String>, theme: &Th) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .p_2p5()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .gap_1p5()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .child(ui_icon(IconName::Terminal, 13.0, theme.accent))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("Jailbreak Ops Console"),
                ),
        )
        .child(
            div()
                .id("docked_ops_console_scroll")
                .flex()
                .flex_col()
                .gap_0p5()
                .p_2()
                .max_h(px(260.0))
                .overflow_y_scroll()
                .rounded(px(4.0))
                .bg(theme.bg_sidebar)
                .children(
                    console
                        .iter()
                        .skip(console.len().saturating_sub(JB_CONSOLE_VISIBLE))
                        .map(|line| {
                            let clr = if line.starts_with("[jb]") || line.starts_with("[tunnel]") {
                                theme.text_subtle
                            } else if line.contains("vuln")
                                || line.contains("risk")
                                || line.contains("!")
                            {
                                theme.status_yellow
                            } else if line.contains("✓") {
                                theme.status_green
                            } else {
                                theme.text_muted
                            };
                            div()
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_xs()
                                .text_color(clr)
                                .child(line.to_string())
                        }),
                ),
        )
}

fn jb_actions_card(
    tunnel_up: bool,
    tunnel_port: u16,
    dev_udid: String,
    target_app_id_str: String,
    live_scans: [(&'static str, &'static str, &'static str); 5],
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .p_2p5()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .gap_2()
        .child(jb_target_label(&target_app_id_str, theme))
        .child(jb_scan_buttons(
            target_app_id_str.clone(),
            live_scans,
            theme,
            cx,
        ))
        .child(jb_ssh_buttons(
            tunnel_up,
            tunnel_port,
            dev_udid,
            target_app_id_str.clone(),
            theme,
            cx,
        ))
}

fn jb_ssh_buttons(
    tunnel_up: bool,
    tunnel_port: u16,
    dev_udid: String,
    target_app_id_str: String,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .gap_2()
        .child({
            let udid_for_dump = dev_udid.clone();
            let target_for_dump = target_app_id_str.clone();
            div()
                .px_2p5()
                .py_1()
                .rounded(px(4.0))
                .cursor_pointer()
                .bg(theme.accent)
                .hover(|s| s.bg(theme.accent_hover))
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event, _window, cx| {
                        dump_ipa_background(
                            udid_for_dump.clone(),
                            target_for_dump.clone(),
                            tunnel_port,
                        );
                        this.state
                            .toast_manager
                            .push_info(&format!("Extracting {target_for_dump} bundle to .ipa"));
                        cx.notify();
                    }),
                )
                .child("Dump Decrypted IPA → MobSF")
        })
        .child({
            let udid_for_tun = dev_udid.clone();
            div()
                .px_2p5()
                .py_1()
                .rounded(px(4.0))
                .cursor_pointer()
                .bg(if tunnel_up {
                    theme.bg_hover
                } else {
                    theme.bg_raised
                })
                .border_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_primary)
                .hover(|s| s.bg(theme.bg_hover))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event, _window, cx| {
                        start_tunnel_background(udid_for_tun.clone(), tunnel_port);
                        this.state
                            .toast_manager
                            .push_info(&format!("Starting tunnel on port {tunnel_port}"));
                        cx.notify();
                    }),
                )
                .child(if tunnel_up {
                    "Tunnel Active (2222)"
                } else {
                    "Start SSH Tunnel (2222)"
                })
        })
}

fn jb_scan_buttons(
    target_app_id_str: String,
    live_scans: [(&'static str, &'static str, &'static str); 5],
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap_2()
        .children(live_scans.into_iter().map(|(label, kind, verb)| {
            let label = label.to_string();
            let target_for_scan = target_app_id_str.clone();
            div()
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .cursor_pointer()
                .bg(theme.bg_raised)
                .border_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_primary)
                .hover(|s| s.bg(theme.bg_hover))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event, _window, cx| {
                        run_frida_scan_background(target_for_scan.clone(), kind);
                        this.state
                            .toast_manager
                            .push_info(&format!("frida {kind}: {verb}"));
                        cx.notify();
                    }),
                )
                .child(label)
        }))
}

fn jb_target_label(target_app_id_str: &str, theme: &Th) -> impl IntoElement {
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
                .gap_1p5()
                .child(ui_icon(IconName::Zap, 13.0, theme.accent))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(format!("Live Frida Scans — targeting {target_app_id_str}")),
                ),
        )
}
