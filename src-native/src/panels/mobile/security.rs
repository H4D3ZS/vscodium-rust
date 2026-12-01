use super::*;

// ─────────────────────────────────────────────────────────────────────────────
pub(super) fn render_security_suite(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let apex = get_apex_state().lock().unwrap_or_else(|e| e.into_inner());

    let connected = !apex.connected_devices.is_empty();
    let device_name = apex
        .connected_devices
        .first()
        .map(|d| d.name.as_str())
        .unwrap_or("No device")
        .to_string();
    let device_ios = apex
        .connected_devices
        .first()
        .map(|d| d.ios_version.as_str())
        .unwrap_or("")
        .to_string();
    let udid = apex.selected_udid.clone().unwrap_or_default();
    let target_app = apex
        .target_app
        .clone()
        .unwrap_or_else(|| "None".to_string());
    let audit_running = apex.bounty_audit_running;
    let status_line = apex.bounty_status_line.clone();
    let console: Vec<String> = apex
        .jb_console
        .tail(crate::panels::apex::JB_CONSOLE_VISIBLE);
    let findings: Vec<crate::panels::apex::SecretFinding> = apex.findings.clone();
    let frida_ok = apex.frida_available;
    let go_ios_ok = apex.go_ios_available;
    let cairn_server_ok = apex.cairn_server_running;
    let cairn_audit_running = apex.cairn_audit_running;
    let cairn_project_id = apex.cairn_project_id.clone();
    let cairn_findings_count = apex.cairn_findings.len();
    let total_findings = findings.len();
    let critical = findings.iter().filter(|f| f.severity == "Critical").count();
    let high = findings.iter().filter(|f| f.severity == "High").count();
    drop(apex);

    div()
        .flex()
        .flex_col()
        .gap_2p5()
        .p_2p5()
        // ── Device status banner ──
        .child(device_banner(
            connected,
            device_name.clone(),
            device_ios.clone(),
            frida_ok,
            go_ios_ok,
            theme,
            cx,
        ))
        // ── Vulnerability score matrix ──
        .child(score_matrix(
            &findings,
            total_findings,
            critical,
            high,
            theme,
        ))
        // ── Target app + quick actions ──
        .child(target_card(
            udid.clone(),
            connected,
            target_app.clone(),
            theme,
            cx,
        ))
        // ── Cairn AI Blackboard Pentest Engine ──
        .child(cairn_card(
            target_app.clone(),
            cairn_server_ok,
            cairn_audit_running,
            cairn_project_id.clone(),
            cairn_findings_count,
            theme,
            cx,
        ))
        // ── MASVS Exploit Module grid ──
        .child(module_grid(target_app.clone(), frida_ok, theme, cx))
        // ── Status line ──
        .child(status_row(audit_running, status_line.clone(), theme, cx))
        // ── Ops Console (scrollable) ──
        .child(console_panel(console, theme))
        // ── Findings list ──
        .child(findings_list(findings.clone(), total_findings, theme, cx))
}

fn console_panel(console: Vec<String>, theme: &Th) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .p_2()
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
                .child(icon_12(IconName::Terminal, theme.accent))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("Security Ops Console"),
                ),
        )
        .child(
            div()
                .id("security_ops_console_scroll")
                .flex()
                .flex_col()
                .gap_0p5()
                .p_1p5()
                .max_h(px(220.0))
                .overflow_y_scroll()
                .rounded(px(4.0))
                .bg(theme.bg_sidebar)
                .children(console.into_iter().map(|line| {
                    let clr = if line.contains("vuln")
                        || line.contains("risk")
                        || line.contains("FAIL")
                    {
                        theme.status_yellow
                    } else if line.contains("✓") || line.contains("PASS") {
                        theme.status_green
                    } else if line.starts_with("[scan]") || line.starts_with("[sentinel]") {
                        theme.text_subtle
                    } else {
                        theme.text_muted
                    };
                    div()
                        .font_family("Cascadia Code, Consolas, monospace")
                        .text_xs()
                        .text_color(clr)
                        .child(line)
                })),
        )
}

fn status_row(
    audit_running: bool,
    status_line: String,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1p5()
        .px_2()
        .py_1()
        .rounded(px(4.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .w(px(6.0))
                .h(px(6.0))
                .rounded_full()
                .bg(if audit_running {
                    rgb(0xf97316u32)
                } else {
                    theme.border_subtle
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .flex_1()
                .child(status_line),
        )
        .child(
            div()
                .px_1p5()
                .py_0p5()
                .rounded(px(3.0))
                .text_xs()
                .text_color(theme.text_muted)
                .bg(theme.bg_sidebar)
                .cursor_pointer()
                .hover(|s| s.bg(theme.bg_hover))
                .child("Clear")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_this, _e, _w, cx| {
                        clear_jb_console();
                        cx.notify();
                    }),
                ),
        )
}

fn score_matrix(
    findings: &[crate::panels::apex::SecretFinding],
    total_findings: usize,
    critical: usize,
    high: usize,
    theme: &Th,
) -> impl IntoElement {
    div().flex().flex_row().gap_1p5().children(
        [
            ("Total", total_findings, theme.text_primary),
            ("Critical", critical, rgb(0xef4444u32)),
            ("High", high, rgb(0xf97316u32)),
            (
                "Medium",
                findings.iter().filter(|f| f.severity == "Medium").count(),
                rgb(0xeab308u32),
            ),
        ]
        .into_iter()
        .map(|(label, count, color)| {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .p_1p5()
                .rounded(px(5.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(color)
                        .child(count.to_string()),
                )
                .child(div().text_xs().text_color(theme.text_muted).child(label))
        }),
    )
}

fn device_banner(
    connected: bool,
    device_name: String,
    device_ios: String,
    frida_ok: bool,
    go_ios_ok: bool,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .p_2()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(if connected {
                    rgb(0x22c55eu32)
                } else {
                    rgb(0xef4444u32)
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(device_name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(if connected {
                                    format!(
                                        "iOS {} · {}",
                                        device_ios,
                                        if frida_ok { "Frida ✓" } else { "Jailed mode" }
                                    )
                                } else {
                                    "Connect a device via USB".to_string()
                                }),
                        ),
                ),
        )
        .child(banner_buttons(go_ios_ok, theme, cx))
}

fn banner_buttons(go_ios_ok: bool, theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(
            // go-ios badge
            div()
                .px_1p5()
                .py_0p5()
                .rounded(px(3.0))
                .text_xs()
                .text_color(if go_ios_ok {
                    rgb(0x22c55eu32)
                } else {
                    theme.text_muted
                })
                .bg(theme.bg_sidebar)
                .border_1()
                .border_color(theme.border_subtle)
                .child(if go_ios_ok {
                    "go-ios ✓"
                } else {
                    "go-ios ✗"
                }),
        )
        .child(
            // Refresh button
            div()
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .bg(theme.bg_hover)
                .hover(|s| s.bg(theme.border_subtle))
                .cursor_pointer()
                .text_xs()
                .text_color(theme.text_muted)
                .child("↻")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_this, _e, _w, cx| {
                        trigger_device_refresh();
                        cx.notify();
                    }),
                ),
        )
}
