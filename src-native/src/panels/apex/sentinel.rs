use super::*;

pub(super) fn render_sentinel_tab(
    apex: &ApexState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let (
        scan_report,
        selected_idx,
        active_poc,
        active_h1,
        is_scanning,
        target_pkg,
        secops_advisories,
        selected_adv_idx,
    ) = (
        apex.last_scan_report.clone(),
        apex.selected_mobhunt_finding,
        apex.active_generated_poc.clone(),
        apex.active_h1_report.clone(),
        apex.is_scanning,
        apex.target_app.clone(),
        apex.secops_advisories.clone(),
        apex.selected_secops_advisory,
    );

    let total_findings = scan_report.as_ref().map(|r| r.total_findings).unwrap_or(0);
    let gate_passed = scan_report
        .as_ref()
        .map(|r| r.gate_passed_count)
        .unwrap_or(0);
    let crit_high = scan_report
        .as_ref()
        .map(|r| r.critical_count + r.high_count)
        .unwrap_or(0);
    let endpoints_count = scan_report
        .as_ref()
        .map(|r| r.api_endpoints.len())
        .unwrap_or(0);
    let duration_ms = scan_report.as_ref().map(|r| r.duration_ms).unwrap_or(0);

    div()
        .flex()
        .flex_col()
        .gap_2p5()
        // ── 1. MobHunt Engine Header & Trigger Card ──
        .child(sentinel_header(
            is_scanning,
            total_findings,
            gate_passed,
            crit_high,
            endpoints_count,
            duration_ms,
            theme,
            cx,
        ))
        // ── 2. Findings Feed with 7-Question Gate Status ──
        .child(sentinel_findings_feed(
            scan_report.clone(),
            selected_idx,
            total_findings,
            theme,
            cx,
        ))
        // ── 3. Selected Finding Inspector, PoC Generator & H1 Export ──
        .child(sentinel_inspector(
            scan_report.clone(),
            selected_idx,
            active_poc,
            active_h1,
            target_pkg.clone(),
            theme,
            cx,
        ))
        // ── 4. Frida Dynamic Instrumentation Presets ──
        .child(sentinel_frida_presets(target_pkg.clone(), theme, cx))
        // ── 5. SecKnowledge 2.0 & Google PageBreak Verified Advisories ──
        .child(render_secops_advisories_section(
            theme,
            &secops_advisories,
            selected_adv_idx,
            cx,
        ))
}

fn sentinel_frida_presets(
    target_pkg: Option<String>,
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
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .child(ui_icon(IconName::Zap, 13.0, theme.status_yellow))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("Frida Dynamic Hook Dispatcher"),
                ),
        )
        .child(frida_preset_grid(target_pkg, theme, cx))
}

fn sentinel_header(
    is_scanning: bool,
    total_findings: usize,
    gate_passed: usize,
    crit_high: usize,
    endpoints_count: usize,
    duration_ms: u64,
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
                                .child(ui_icon(IconName::Shield, 14.0, theme.accent))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child("MobHunt Native SAST & Bug Bounty Engine"),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.text_muted)
                                                .child("Multi-threaded SAST scanner & 7-Question Bounty Gate (Pure Rust Core)"),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .px_3()
                                .py_1()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if is_scanning { theme.bg_raised } else { theme.accent })
                                .hover(|s| s.bg(theme.accent_hover))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                                    let root = this.state.workspace.root.clone();
                                    trigger_workspace_scan(root);
                                    this.state.toast_manager.push_info("MobHunt: Parallel static audit started across workspace...");
                                    cx.notify();
                                }))
                                .child(if is_scanning { "Auditing..." } else { "⚡ Run Full SAST Audit" }),
                        ),
                )
                // Metrics bar
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .children([
                            ("Total SAST", total_findings.to_string(), "findings", theme.text_primary),
                            ("Gate Passed", gate_passed.to_string(), "bounty eligible", theme.status_green),
                            ("Crit / High", crit_high.to_string(), "vulnerabilities", theme.status_red),
                            ("Endpoints", endpoints_count.to_string(), "routes extracted", theme.accent),
                            ("Execution", format!("{duration_ms}ms"), "rayon parallel", theme.text_muted),
                        ].into_iter().map(|(label, val, note, col)| {
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .p_2()
                                .rounded(px(4.0))
                                .bg(theme.bg_raised)
                                .gap_0p5()
                                .child(div().text_xs().text_color(theme.text_muted).child(label))
                                .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(col).child(val))
                                .child(div().text_xs().text_color(theme.text_subtle).child(note))
                        }))
                )
}

fn frida_preset_grid(
    target_pkg: Option<String>,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .children([
                            (
                                "Flutter BoringSSL Pinning Bypass",
                                "Hooks session_verify_cert_chain across libflutter.so and Flutter.framework",
                                ::engine::domain::sentinel::frida_presets::FridaPresetKind::FlutterBoringSsl,
                            ),
                            (
                                "Android OkHttp & Conscrypt SSL Bypass",
                                "Hooks CertificatePinner.check() & TrustManager.checkServerTrusted",
                                ::engine::domain::sentinel::frida_presets::FridaPresetKind::AndroidOkHttpTrustManager,
                            ),
                            (
                                "iOS SecTrust Pinning Bypass",
                                "Hooks SecTrustEvaluate and SecTrustEvaluateWithError for Darwin TLS",
                                ::engine::domain::sentinel::frida_presets::FridaPresetKind::IosSecTrustPinning,
                            ),
                            (
                                "Universal Root & Jailbreak Bypass",
                                "Hooks filesystem detection paths, Cydia/Substrate binaries, and test keys",
                                ::engine::domain::sentinel::frida_presets::FridaPresetKind::UniversalJailbreakRoot,
                            ),
                        ].into_iter().map(|(name, desc, preset)| {
                            let target_pkg_clone = target_pkg.clone();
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
                                        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(theme.text_primary).child(name))
                                        .child(div().text_xs().text_color(theme.text_muted).child(desc)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .px_2()
                                                .py_1()
                                                .rounded(px(3.0))
                                                .cursor_pointer()
                                                .bg(theme.accent)
                                                .hover(|s| s.bg(theme.accent_hover))
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(0xffffff))
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                                    let target = target_pkg_clone.as_deref().unwrap_or("com.target.app").to_string();
                                                    let preset_name = preset.name().to_string();
                                                    let script = preset.script_source();
                                                    run_frida_script_background(target.clone(), preset_name.clone(), script);
                                                    this.state.toast_manager.push_info(&format!("Frida preset '{preset_name}' starting on {target}"));
                                                    cx.notify();
                                                }))
                                                .child("Run Hook"),
                                        )
                                )
                        }))
}
