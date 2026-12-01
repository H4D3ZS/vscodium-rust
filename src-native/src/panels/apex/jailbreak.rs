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
        .child(
            div()
                .flex()
                .flex_col()
                .p_2p5()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(if dev.is_some() { theme.border_subtle } else { rgb(0xef4444).opacity(0.35) })
                .gap_2()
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
                                .child(icon_14(IconName::Smartphone, if dev.is_some() { theme.accent } else { rgb(0xef4444) }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if dev.is_some() { theme.text_primary } else { rgb(0xef4444) })
                                                .child(if let Some(ref d) = dev {
                                                    format!("{} — {}", d.name, d.model)
                                                } else {
                                                    "iPhone Disconnected (USB Unplugged / Trust Dialog Pending)".to_string()
                                                })
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.text_subtle)
                                                .child(if let Some(ref d) = dev {
                                                    format!("iOS {} • {} • {}", d.ios_version, d.connection, d.udid)
                                                } else {
                                                    "Connect iPhone via USB cable, tap 'Trust This Computer', and click 'Scan Mux'".to_string()
                                                })
                                        )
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
                                        .rounded(px(3.0))
                                        .bg(theme.bg_raised)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .cursor_pointer()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, _w, cx| {
                                            trigger_device_refresh();
                                            this.state.toast_manager.push_info("Probing USB mux for iOS devices & apps...");
                                            cx.notify();
                                        }))
                                        .child("Scan Mux")
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(if dev.is_some() { rgb(0x052e16) } else { rgb(0x381010) })
                                        .border_1()
                                        .border_color(if dev.is_some() { rgb(0x15803d) } else { rgb(0x7f1d1d) })
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if is_scanning {
                                            theme.status_yellow
                                        } else if dev.is_some() {
                                            rgb(0x4ade80)
                                        } else {
                                            rgb(0xf87171)
                                        })
                                        .child(if is_scanning { "SCANNING..." } else if dev.is_some() { "CONNECTED" } else { "DISCONNECTED" })
                                )
                        )
                )
                // Row 2: Toolchain & Diagnostics Badges
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        // go-ios status
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_raised)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("go-ios:")
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if go_ios_ready { rgb(0x4ade80) } else { rgb(0xf87171) })
                                        .child(if go_ios_ready { "✓ ready" } else { "✕ missing (ios.exe)" })
                                )
                        )
                        // Frida status
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_raised)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("Frida:")
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if frida_ready { rgb(0x4ade80) } else { rgb(0xf87171) })
                                        .child(if frida_ready { "✓ ready" } else { "missing (pip install frida-tools)" })
                                )
                        )
                        // SSH Tunnel status
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_raised)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("SSH :2222:")
                                )
                                .child(
                                    div()
                                        .font_family("Cascadia Code, Consolas, monospace")
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if tunnel_reachable { rgb(0x4ade80) } else { theme.text_muted })
                                        .child(if tunnel_reachable { "✓ Online" } else { "Closed (unreachable)" })
                                )
                        )
                        // Target App
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_raised)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("Target App:")
                                )
                                .child(
                                    div()
                                        .font_family("Cascadia Code, Consolas, monospace")
                                        .text_xs()
                                        .text_color(theme.accent)
                                        .child(target_app_id.unwrap_or_else(|| "None selected".to_string()))
                                )
                        )
                )
        )
        // ── Live Frida Scans & SSH controls ──
        .child(
            div()
                .flex()
                .flex_col()
                .p_2p5()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .gap_2()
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
                                .gap_1p5()
                                .child(ui_icon(IconName::Zap, 13.0, theme.accent))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child(format!("Live Frida Scans — targeting {target_app_id_str}"))
                                )
                        )
                )
                .child(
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
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(
                            {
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
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                        dump_ipa_background(udid_for_dump.clone(), target_for_dump.clone(), tunnel_port);
                                        this.state.toast_manager.push_info(&format!("Extracting {target_for_dump} bundle to .ipa"));
                                        cx.notify();
                                    }))
                                    .child("Dump Decrypted IPA → MobSF")
                            }
                        )
                        .child(
                            {
                                let udid_for_tun = dev_udid.clone();
                                div()
                                    .px_2p5()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .bg(if tunnel_up { theme.bg_hover } else { theme.bg_raised })
                                    .border_1()
                                    .border_color(theme.border_subtle)
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text_primary)
                                    .hover(|s| s.bg(theme.bg_hover))
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                        start_tunnel_background(udid_for_tun.clone(), tunnel_port);
                                        this.state.toast_manager.push_info(&format!("Starting tunnel on port {tunnel_port}"));
                                        cx.notify();
                                    }))
                                    .child(if tunnel_up { "Tunnel Active (2222)" } else { "Start SSH Tunnel (2222)" })
                            }
                        )
                )
        )
        // ── Device on-device apps ──
        .child(
            div()
                .flex()
                .flex_col()
                .p_2p5()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("On-device Applications (Live go-ios Inventory)")
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(format!("{} apps detected", apps_list.len()))
                        )
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .children(
                            apps_list.into_iter().map(|app| {
                                let pkg = app.bundle_id.clone();
                                let name = app.display_name.clone();
                                let ver = app.version.clone();
                                let app_type = app.app_type.clone();
                                let allows_arbitrary = app.allows_arbitrary_loads;
                                let schemes_count = app.schemes.len();
                                let dev_udid_app = dev_udid.clone();

                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .p_2()
                                    .rounded(px(4.0))
                                    .bg(theme.bg_raised)
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_0p5()
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_family("Cascadia Code, Consolas, monospace")
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(theme.text_primary)
                                                            .child(pkg.clone())
                                                    )
                                                    .children(if allows_arbitrary {
                                                        Some(
                                                            div()
                                                                .px_1()
                                                                .py_0p5()
                                                                .rounded(px(2.0))
                                                                .bg(theme.status_yellow.opacity(0.2))
                                                                .text_xs()
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(theme.status_yellow)
                                                                .child("ATS Insecure")
                                                        )
                                                    } else {
                                                        None
                                                    })
                                                    .children(if schemes_count > 0 {
                                                        Some(
                                                            div()
                                                                .px_1()
                                                                .py_0p5()
                                                                .rounded(px(2.0))
                                                                .bg(theme.accent.opacity(0.15))
                                                                .text_xs()
                                                                .text_color(theme.accent)
                                                                .child(format!("{schemes_count} schemes"))
                                                        )
                                                    } else {
                                                        None
                                                    })
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.text_subtle)
                                                    .child(format!("{name} • v{ver} • {app_type}"))
                                            )
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap_1()
                                            // Analyze in APEX
                                            .child({
                                                let pkg_for_audit = pkg.clone();
                                                div()
                                                    .px_2()
                                                    .py_1()
                                                    .rounded(px(3.0))
                                                    .bg(theme.accent)
                                                    .hover(|s| s.bg(theme.accent_hover))
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgb(0xffffff))
                                                    .cursor_pointer()
                                                    .child("Analyze in APEX")
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _event, _window, cx| {
                                                            let count = analyze_app_in_apex(&pkg_for_audit);
                                                            if let Ok(mut a) = get_apex_state().lock() {
                                                                a.active_tab = ApexSubTab::Scanner;
                                                            }
                                                            this.state.layout.activity = crate::domain::layout::ActivityTab::ApexSecurity;
                                                            this.state
                                                                .toast_manager
                                                                .push_success(&format!("Audited {pkg_for_audit}: imported {count} findings into APEX Scanner"));
                                                            cx.notify();
                                                        }),
                                                    )
                                            })
                                            // Trace (Frida)
                                            .child({
                                                let pkg_for_frida = pkg.clone();
                                                div()
                                                    .px_1p5()
                                                    .py_1()
                                                    .rounded(px(3.0))
                                                    .bg(theme.bg_card)
                                                    .hover(|s| s.bg(theme.bg_hover))
                                                    .border_1()
                                                    .border_color(theme.border_subtle)
                                                    .text_xs()
                                                    .text_color(theme.text_primary)
                                                    .cursor_pointer()
                                                    .child("Trace")
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _event, _window, cx| {
                                                            run_frida_scan_background(pkg_for_frida.clone(), "trace_objc");
                                                            this.state
                                                                .toast_manager
                                                                .push_info(&format!("Live tracing ObjC calls for {pkg_for_frida}"));
                                                            cx.notify();
                                                        }),
                                                    )
                                            })
                                            // Dump IPA
                                            .child({
                                                let pkg_for_dump = pkg.clone();
                                                let dev_udid_d = dev_udid_app.clone();
                                                div()
                                                    .px_1p5()
                                                    .py_1()
                                                    .rounded(px(3.0))
                                                    .bg(theme.bg_card)
                                                    .hover(|s| s.bg(theme.bg_hover))
                                                    .border_1()
                                                    .border_color(theme.border_subtle)
                                                    .text_xs()
                                                    .text_color(theme.text_primary)
                                                    .cursor_pointer()
                                                    .child("Dump")
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _event, _window, cx| {
                                                            dump_ipa_background(dev_udid_d.clone(), pkg_for_dump.clone(), tunnel_port);
                                                            this.state
                                                                .toast_manager
                                                                .push_info(&format!("Dumping {pkg_for_dump} to .ipa"));
                                                            cx.notify();
                                                        }),
                                                    )
                                            })
                                    )
                            })
                        )
                )
        )
        // ── Live console ──
        .child(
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
                                .child("Jailbreak Ops Console")
                        )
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
                        .children(console.iter().skip(console.len().saturating_sub(JB_CONSOLE_VISIBLE)).map(|line| {
                            let clr = if line.starts_with("[jb]") || line.starts_with("[tunnel]") {
                                theme.text_subtle
                            } else if line.contains("vuln") || line.contains("risk") || line.contains("!") {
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
                        }))
                )
        )
}
