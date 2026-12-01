use super::*;

pub(super) fn render_sentinel_tab(
    apex: &ApexState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let (scan_report, selected_idx, active_poc, active_h1, is_scanning, target_pkg, secops_advisories, selected_adv_idx) = (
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
    let gate_passed = scan_report.as_ref().map(|r| r.gate_passed_count).unwrap_or(0);
    let crit_high = scan_report.as_ref().map(|r| r.critical_count + r.high_count).unwrap_or(0);
    let endpoints_count = scan_report.as_ref().map(|r| r.api_endpoints.len()).unwrap_or(0);
    let duration_ms = scan_report.as_ref().map(|r| r.duration_ms).unwrap_or(0);

    div()
        .flex()
        .flex_col()
        .gap_2p5()
        // ── 1. MobHunt Engine Header & Trigger Card ──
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
                ),
        )
        // ── 2. Findings Feed with 7-Question Gate Status ──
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
                                .child("Vulnerability Triage (7-Question Gate Filtered)"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(format!("{total_findings} items cataloged")),
                        ),
                )
                .child(match scan_report {
                    None => div()
                        .p_3()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child("No static scan executed yet. Click 'Run Full SAST Audit' above to inspect the repository or decompiled bundle.")
                        .into_any_element(),
                    Some(ref report) if report.findings.is_empty() => div()
                        .p_3()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .text_xs()
                        .text_color(theme.status_green)
                        .child("✓ 0 High/Critical findings detected. Clean security posture.")
                        .into_any_element(),
                    Some(ref report) => {
                        let findings_view = div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .children(report.findings.iter().enumerate().take(25).map(|(idx, f)| {
                                let is_sel = selected_idx == Some(idx);
                                let (gate_text, gate_color) = match f.gate.status {
                                    ::engine::domain::mobhunt::models::GateStatus::Passed => ("✓ PASSED", theme.status_green),
                                    ::engine::domain::mobhunt::models::GateStatus::NeedsManualPoc => ("⚠️ NEEDS POC", theme.status_yellow),
                                    ::engine::domain::mobhunt::models::GateStatus::KilledNeverSubmit(_) => ("✕ NEVER SUBMIT", theme.status_red),
                                    _ => ("FLAGGED", theme.text_muted),
                                };
                                let sev_color = match f.severity {
                                    ::engine::domain::mobhunt::models::Severity::Critical => theme.status_red,
                                    ::engine::domain::mobhunt::models::Severity::High => theme.status_yellow,
                                    ::engine::domain::mobhunt::models::Severity::Medium => theme.accent,
                                    _ => theme.text_muted,
                                };

                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .p_2()
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .bg(if is_sel { rgb(0x1a2638) } else { theme.bg_raised })
                                    .border_1()
                                    .border_color(if is_sel { theme.accent } else { rgba(0x00000000) })
                                    .hover(|s| s.bg(theme.bg_hover))
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |_this, _event, _window, cx| {
                                        if let Ok(mut a) = get_apex_state().lock() {
                                            a.selected_mobhunt_finding = Some(idx);
                                            a.active_generated_poc = None;
                                            a.active_h1_report = None;
                                        }
                                        cx.notify();
                                    }))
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
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(theme.text_primary)
                                                            .child(f.title.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family("Cascadia Code, Consolas, monospace")
                                                            .text_xs()
                                                            .text_color(theme.text_subtle)
                                                            .child(format!("[{}]", f.rule_id)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .font_family("Cascadia Code, Consolas, monospace")
                                                    .text_xs()
                                                    .text_color(theme.text_muted)
                                                    .child(format!("{}:{}", f.file_path, f.line)),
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
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded(px(3.0))
                                                    .bg(theme.bg_card)
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(gate_color)
                                                    .child(gate_text),
                                            )
                                            .child(
                                                div()
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded(px(3.0))
                                                    .bg(theme.bg_card)
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(sev_color)
                                                    .child(f.severity.as_str()),
                                            ),
                                    )
                            }));
                        findings_view.into_any_element()
                    }
                }),
        )
        // ── 3. Selected Finding Inspector, PoC Generator & H1 Export ──
        .child(
            if let (Some(report), Some(idx)) = (scan_report.as_ref(), selected_idx) {
                if let Some(f) = report.findings.get(idx) {
                    let finding_clone = f.clone();
                    let finding_clone_for_h1 = f.clone();
                    let target_app_clone = report.target_app.clone();
                    let target_pkg_str = target_pkg.clone().unwrap_or_else(|| report.target_app.identifier.clone());


                    div()
                        .flex()
                        .flex_col()
                        .p_2p5()
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.accent)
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
                                        .text_color(theme.accent)
                                        .child(format!("Finding Detail: {}", f.title)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(3.0))
                                                .cursor_pointer()
                                                .bg(theme.accent)
                                                .hover(|s| s.bg(theme.accent_hover))
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(0xffffff))
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |_this, _event, _window, cx| {
                                                    let poc = ::engine::domain::mobhunt::MobHuntEngine::generate_poc(&finding_clone, Some(&target_pkg_str));
                                                    if let Ok(mut a) = get_apex_state().lock() {
                                                        if let Some(ref p) = poc {
                                                            a.jb_console.push(format!("[poc] ✓ Synthesized {}: {}", p.title, p.payload_or_command));
                                                        }
                                                        a.active_generated_poc = poc;
                                                    }
                                                    cx.notify();
                                                }))
                                                .child("⚡ Synthesize PoC"),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(3.0))
                                                .cursor_pointer()
                                                .bg(theme.bg_raised)
                                                .border_1()
                                                .border_color(theme.border_subtle)
                                                .hover(|s| s.bg(theme.bg_hover))
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                                    let h1 = ::engine::domain::mobhunt::MobHuntEngine::generate_h1_report(&finding_clone_for_h1, Some(&target_app_clone));
                                                    let slug: String = finding_clone_for_h1
                                                        .rule_id
                                                        .chars()
                                                        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
                                                        .collect::<String>()
                                                        .trim_matches('-')
                                                        .to_string();
                                                    let slug = if slug.is_empty() { "finding".to_string() } else { slug };
                                                    if !this.state.workspace.is_open {
                                                        if let Ok(mut a) = get_apex_state().lock() {
                                                            a.jb_console.push("[h1] Open a folder first: the report is written to <workspace>/reports/".to_string());
                                                        }
                                                        return;
                                                    }
                                                    let dir = this.state.workspace.root.join("reports");
                                                    if let Err(e) = std::fs::create_dir_all(&dir) {
                                                        if let Ok(mut a) = get_apex_state().lock() {
                                                            a.jb_console.push(format!("[h1] cannot create reports/: {e}"));
                                                        }
                                                        return;
                                                    }
                                                    let path = dir.join(format!("h1-{slug}.md"));
                                                    match std::fs::write(&path, &h1) {
                                                        Ok(()) => {
                                                            if let Ok(mut a) = get_apex_state().lock() {
                                                                a.jb_console.push(format!("[h1] ✓ Wrote {}", path.display()));
                                                                a.active_h1_report = Some(h1);
                                                            }
                                                        }
                                                        Err(e) => {
                                                            if let Ok(mut a) = get_apex_state().lock() {
                                                                a.jb_console.push(format!("[h1] write failed: {e}"));
                                                            }
                                                        }
                                                    }
                                                    cx.notify();
                                                }))
                                                .child("Save H1 Report"),
                                        ),
                                ),
                        )

                        .child(div().text_xs().text_color(theme.text_muted).child(f.description.clone()))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .p_2()
                                .rounded(px(4.0))
                                .bg(rgb(0x0e131f))
                                .border_1()
                                .border_color(rgb(0x1a2438))
                                .child(
                                    div()
                                        .font_family("Cascadia Code, Consolas, monospace")
                                        .text_xs()
                                        .text_color(rgb(0xa5b4fc))
                                        .child(if f.snippet.is_empty() { "No source snippet available".to_string() } else { f.snippet.clone() }),

                                ),
                        )
                        .child(
                            if let Some(ref poc) = active_poc {
                                div()
                                    .flex()
                                    .flex_col()
                                    .p_2()
                                    .rounded(px(4.0))
                                    .bg(rgb(0x131f1a))
                                    .border_1()
                                    .border_color(theme.status_green)
                                    .gap_1()
                                    .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(theme.status_green).child(poc.title.clone()))
                                    .child(div().text_xs().text_color(theme.text_muted).child(poc.execution_instructions.clone()))
                                    .child(
                                        div()
                                            .p_1p5()
                                            .rounded(px(3.0))
                                            .bg(rgb(0x0a110e))
                                            .font_family("Cascadia Code, Consolas, monospace")
                                            .text_xs()
                                            .text_color(rgb(0x86efac))
                                            .child(poc.payload_or_command.clone()),
                                    )
                                    .into_any_element()
                            } else {
                                div().into_any_element()
                            }
                        )
                        .child(
                            if let Some(ref h1) = active_h1 {
                                div()
                                    .flex()
                                    .flex_col()
                                    .p_2()
                                    .rounded(px(4.0))
                                    .bg(rgb(0x181e2b))
                                    .border_1()
                                    .border_color(theme.accent)
                                    .gap_1()
                                    .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(theme.accent).child("Generated HackerOne Markdown"))
                                    .child(
                                        div()
                                            .p_1p5()
                                            .rounded(px(3.0))
                                            .bg(rgb(0x0b0e14))
                                            .font_family("Cascadia Code, Consolas, monospace")
                                            .text_xs()
                                            .text_color(rgb(0xe2e8f0))
                                            .child(h1.lines().take(12).collect::<Vec<_>>().join("\n")),
                                    )
                                    .into_any_element()
                            } else {
                                div().into_any_element()
                            }
                        )
                        .into_any_element()
                } else {
                    div().into_any_element()
                }
            } else {
                div().into_any_element()
            }
        )
        // ── 4. Frida Dynamic Instrumentation Presets ──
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
                        .gap_1p5()
                        .child(ui_icon(IconName::Zap, 13.0, theme.status_yellow))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("Frida Dynamic Hook Dispatcher"),
                        )
                )
                .child(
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

                ),
        )
        // ── 5. SecKnowledge 2.0 & Google PageBreak Verified Advisories ──
        .child(render_secops_advisories_section(theme, &secops_advisories, selected_adv_idx, cx))
}

