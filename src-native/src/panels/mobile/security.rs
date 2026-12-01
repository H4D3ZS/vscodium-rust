use super::*;
use crate::panels::apex::{
    audit_target_app_background, clear_jb_console, execute_exploit_module_background,
    trigger_device_refresh,
};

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

fn findings_list(
    findings: Vec<crate::panels::apex::SecretFinding>,
    total_findings: usize,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let sev_color = |sev: &str| match sev {
        "Critical" => rgb(0xef4444u32),
        "High" => rgb(0xf97316u32),
        "Medium" => rgb(0xeab308u32),
        _ => rgb(0x22c55eu32),
    };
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
                        .child(icon_12(IconName::Shield, rgb(0xf97316u32)))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("Findings"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_full()
                                        .text_xs()
                                        .bg(if total_findings > 0 { rgb(0xef4444u32) } else { theme.bg_sidebar })
                                        .text_color(rgb(0xffffffu32))
                                        .child(total_findings.to_string()),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("security_findings_scroll")
                        .flex()
                        .flex_col()
                        .gap_1()
                        .max_h(px(200.0))
                        .overflow_y_scroll()
                        .children(if findings.is_empty() {
                            vec![
                                div()
                                    .text_xs()
                                    .text_color(theme.text_muted)
                                    .child("No findings yet: run an audit or exploit module to populate.")
                                    .into_any_element()
                            ]
                        } else {
                            findings.into_iter().map(|f| {
                                let sev_clr = sev_color(f.severity);
                                let rule_title = f.rule.clone();
                                let file_loc = format!("{}:{}", f.file, f.line);
                                let snippet_text = f.snippet.clone();
                                let prompt_msg = format!("@Security Analyze mobile vulnerability finding '{}' in {} (Code: {})", rule_title, file_loc, snippet_text);
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .px_2()
                                    .py_1p5()
                                    .rounded(px(4.0))
                                    .bg(theme.bg_sidebar)
                                    .border_1()
                                    .border_color(theme.border_subtle)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.bg_hover).border_color(theme.accent))
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _e, _w, cx| {
                                        this.state.set_agent_mode("Security");
                                        this.state.layout.right_open = true;
                                        this.state.layout.right_tab = crate::state::RightSidebarTab::AgentChat;
                                        this.state.chat.composer = prompt_msg.clone();
                                        this.state.toast_manager.push_info(&format!("Routing finding '{}' to Security Agent", rule_title));
                                        cx.notify();
                                    }))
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
                                                    .child(
                                                        div()
                                                            .px_1()
                                                            .rounded(px(2.0))
                                                            .text_xs()
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(sev_clr)
                                                            .bg(theme.bg_card)
                                                            .child(f.severity.to_string()),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(theme.text_primary)
                                                            .child(f.rule.clone()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded(px(3.0))
                                                    .bg(theme.bg_card)
                                                    .text_xs()
                                                    .text_color(theme.accent)
                                                    .child(icon_12(IconName::Shield, theme.accent))
                                                    .child("Analyze"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.text_muted)
                                            .child(format!("{}: {}", file_loc, snippet_text)),
                                    )
                                    .into_any_element()
                            }).collect()
                        })
                )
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

fn module_grid(
    target_app: String,
    frida_ok: bool,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1p5()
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
                .gap_1p5()
                .child(icon_14(IconName::Shield, theme.accent))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("MASVS Exploit Modules"),
                )
                .child(
                    div().flex_1().flex().justify_end().child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(3.0))
                            .text_xs()
                            .text_color(if frida_ok {
                                rgb(0x22c55eu32)
                            } else {
                                rgb(0xf97316u32)
                            })
                            .bg(theme.bg_sidebar)
                            .child(if frida_ok {
                                "Frida live"
                            } else {
                                "Static / go-ios"
                            }),
                    ),
                ),
        )
        .child(
            div().flex().flex_col().gap_1().children(
                [
                    (
                        "SSL Pinning Bypass",
                        "MASVS-NETWORK",
                        "Bypass cert pinning and proxy HTTPS traffic",
                    ),
                    (
                        "Keychain Extraction",
                        "MASVS-STORAGE",
                        "Dump Keychain items and access groups",
                    ),
                    (
                        "Biometric Bypass",
                        "MASVS-AUTH",
                        "Patch LocalAuthentication to skip biometrics",
                    ),
                    (
                        "Deep Link Attack",
                        "MASVS-PLATFORM",
                        "Fuzz custom URL schemes and deep links",
                    ),
                    (
                        "Crypto Key Dump",
                        "MASVS-CRYPTO",
                        "Extract hardcoded keys and weak cipher usage",
                    ),
                    (
                        "Anti-Tamper Bypass",
                        "MASVS-RESILIENCE",
                        "Disable jailbreak detection and anti-debug",
                    ),
                    (
                        "Permission Audit",
                        "MASVS-PRIVACY",
                        "Enumerate runtime permissions and IDFA usage",
                    ),
                    (
                        "Code Injection",
                        "MASVS-CODE",
                        "Probe for SQLi, injection, and unsafe deserialization",
                    ),
                    (
                        "WebView Attack",
                        "MASVS-PLATFORM",
                        "Audit WKWebView JS bridge and file:// access",
                    ),
                ]
                .into_iter()
                .map(|(module, category, desc)| {
                    let module_s = module.to_string();
                    let module_fire = module_s.clone();
                    let tgt = target_app.clone();
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .px_2()
                        .py_1p5()
                        .rounded(px(5.0))
                        .bg(theme.bg_sidebar)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .hover(|s| s.bg(theme.bg_hover).border_color(theme.accent))
                        .cursor_pointer()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child(module_s.clone()),
                                        )
                                        .child(
                                            div()
                                                .px_1()
                                                .rounded(px(2.0))
                                                .text_xs()
                                                .text_color(theme.accent)
                                                .bg(theme.bg_card)
                                                .child(category),
                                        ),
                                )
                                .child(div().text_xs().text_color(theme.text_muted).child(desc)),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.accent)
                                .hover(|s| s.bg(theme.accent_hover))
                                .text_xs()
                                .text_color(rgb(0xffffffu32))
                                .child("Run")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |_this, _e, _w, cx| {
                                        execute_exploit_module_background(
                                            module_fire.clone(),
                                            tgt.clone(),
                                        );
                                        cx.notify();
                                    }),
                                ),
                        )
                }),
            ),
        )
}

fn cairn_card(
    target_app: String,
    cairn_server_ok: bool,
    cairn_audit_running: bool,
    cairn_project_id: Option<String>,
    cairn_findings_count: usize,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let target_audit = target_app.clone();
    div()
                .flex()
                .flex_col()
                .gap_1p5()
                .p_2()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(if cairn_server_ok { rgb(0x22c55e44) } else { theme.border_subtle })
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
                                .child(icon_14(IconName::Brain, rgb(0xa855f7)))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child("Cairn AI Pentest Engine"),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .text_xs()
                                        .bg(if cairn_server_ok { rgb(0x22c55e22) } else { rgb(0xef444422) })
                                        .text_color(if cairn_server_ok { rgb(0x22c55e) } else { rgb(0xef4444) })
                                        .child(if cairn_server_ok { "Ready (:8000)" } else { "Server Offline" }),
                                ),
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
                                        .rounded(px(3.0))
                                        .bg(theme.bg_sidebar)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .cursor_pointer()
                                        .text_xs()
                                        .text_color(theme.text_primary)
                                        .child("Start Server")
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, _w, cx| {
                                            crate::panels::apex::launch_cairn_server_background();
                                            this.state.toast_manager.push_info("Launching Cairn server on port 8000...");
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(if let Some(ref pid) = cairn_project_id {
                                    format!("Active Project: {} ({} facts)", pid, cairn_findings_count)
                                } else {
                                    "Multi-agent OODA state-space search for iOS vulnerabilities".to_string()
                                }),
                        )
                        .child(
                            div()
                                .px_2p5()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(rgb(0x9333ea))
                                .hover(|s| s.bg(rgb(0x7e22ce)))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .child(if cairn_audit_running { "Auditing..." } else { "Run AI Pentest" })
                                .on_mouse_down(MouseButton::Left, cx.listener({
                                    let tgt = target_audit.clone();
                                    move |this, _e, _w, cx| {
                                        crate::panels::apex::start_cairn_pentest_background(
                                            format!("iOS App: {}", tgt),
                                            "Bypass authentication, extract sensitive keychain keys, find unsafe deep-link handlers".to_string(),
                                        );
                                        this.state.toast_manager.push_info("Dispatched Cairn AI Pentest Job to blackboard");
                                        cx.notify();
                                    }
                                })),
                        ),
                )
}

fn target_card(
    udid: String,
    connected: bool,
    target_app: String,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let target_audit = target_app.clone();
    let udid_audit = udid.clone();
    div()
        .flex()
        .flex_col()
        .gap_1p5()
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
                .gap_1p5()
                .child(icon_14(IconName::Zap, theme.accent))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("Target App"),
                )
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(target_app.clone()),
                ),
        )
        .child(
            div().flex().flex_row().gap_1p5().children(
                [
                    ("Run MASVS Audit", true, true),
                    ("Dump IPA", false, connected),
                    ("Screenshot", false, connected),
                ]
                .into_iter()
                .map(|(label, is_primary, enabled)| {
                    let lbl = label.to_string();
                    let target_c = target_audit.clone();
                    let udid_c = udid_audit.clone();
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .px_1p5()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(if is_primary {
                            theme.accent
                        } else {
                            theme.bg_hover
                        })
                        .hover(|s| {
                            s.bg(if is_primary {
                                theme.accent_hover
                            } else {
                                theme.border_subtle
                            })
                        })
                        .cursor_pointer()
                        .text_xs()
                        .text_color(if enabled {
                            rgb(0xffffffu32)
                        } else {
                            theme.text_muted
                        })
                        .child(lbl.clone())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |_this, _e, _w, cx| {
                                if !enabled {
                                    return;
                                }
                                if lbl.contains("Audit") {
                                    audit_target_app_background(target_c.clone());
                                } else if lbl.contains("Dump") {
                                    crate::panels::apex::dump_ipa_background(
                                        udid_c.clone(),
                                        target_c.clone(),
                                        2222,
                                    );
                                } else if lbl.contains("Screenshot") {
                                    crate::panels::apex::capture_device_screenshot_background(
                                        udid_c.clone(),
                                    );
                                }
                                cx.notify();
                            }),
                        )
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
        .child(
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
                ),
        )
}
