use super::*;

pub(super) fn sentinel_findings_feed(
    scan_report: Option<::engine::domain::mobhunt::models::ScanReport>,
    selected_idx: Option<usize>,
    total_findings: usize,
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
                            .children(report.findings.iter().enumerate().take(25).map(|(idx, f)| finding_item(idx, f, selected_idx, theme, cx)));
                        findings_view.into_any_element()
                    }
                })
}

pub(super) fn finding_item(
    idx: usize,
    f: &::engine::domain::mobhunt::models::Finding,
    selected_idx: Option<usize>,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let is_sel = selected_idx == Some(idx);
    let (gate_text, gate_color) = match f.gate.status {
        ::engine::domain::mobhunt::models::GateStatus::Passed => ("✓ PASSED", theme.status_green),
        ::engine::domain::mobhunt::models::GateStatus::NeedsManualPoc => {
            ("⚠️ NEEDS POC", theme.status_yellow)
        }
        ::engine::domain::mobhunt::models::GateStatus::KilledNeverSubmit(_) => {
            ("✕ NEVER SUBMIT", theme.status_red)
        }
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
        .bg(if is_sel {
            rgb(0x1a2638)
        } else {
            theme.bg_raised
        })
        .border_1()
        .border_color(if is_sel {
            theme.accent
        } else {
            rgba(0x00000000)
        })
        .hover(|s| s.bg(theme.bg_hover))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_this, _event, _window, cx| {
                if let Ok(mut a) = get_apex_state().lock() {
                    a.selected_mobhunt_finding = Some(idx);
                    a.active_generated_poc = None;
                    a.active_h1_report = None;
                }
                cx.notify();
            }),
        )
        .child(finding_title(f, theme))
        .child(finding_badges(f, gate_text, gate_color, sev_color, theme))
}

pub(super) fn finding_badges(
    f: &::engine::domain::mobhunt::models::Finding,
    gate_text: &'static str,
    gate_color: Rgba,
    sev_color: Rgba,
    theme: &Th,
) -> impl IntoElement {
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
        )
}

pub(super) fn finding_title(
    f: &::engine::domain::mobhunt::models::Finding,
    theme: &Th,
) -> impl IntoElement {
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
        )
}
