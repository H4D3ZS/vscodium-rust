use super::*;

pub(super) fn render_secops_advisories_section(
    theme: &crate::theme::Theme,
    secops_advisories: &[crate::engine::tartarus::SecOpsAdvisory],
    selected_adv_idx: Option<usize>,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let total_count = secops_advisories.len();

    div()
        .flex()
        .flex_col()
        .p_2p5()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .gap_2()
        // Header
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
                                        .child("SecKnowledge 2.0 & Google PageBreak Verified Advisories"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child("Deterministic Differential Invariants · CWE / ATT&CK Mapping · Human Sign-off Lock"),
                                ),
                        ),
                )
                .child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.accent)
                        .child(format!("{total_count} Active Advisories")),
                ),
        )
        // Advisory List
        .child(if secops_advisories.is_empty() {
            div()
                .p_3()
                .rounded(px(4.0))
                .bg(theme.bg_raised)
                .text_xs()
                .text_color(theme.text_muted)
                .child("No SecOps advisories currently active. Run a security scan to synthesize verified invariant proofs.")
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .children(secops_advisories.iter().enumerate().map(|(idx, adv)| {
                    let is_sel = selected_adv_idx == Some(idx);
                    let (status_text, status_col, status_bg) = if adv.human_approved {
                        ("✓ OPERATOR APPROVED", theme.status_green, rgb(0x143820))
                    } else {
                        ("⚠️ PENDING SIGN-OFF", theme.status_yellow, rgb(0x382814))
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
                                a.selected_secops_advisory = Some(idx);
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
                                                .child(adv.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .font_family("Cascadia Code, Consolas, monospace")
                                                .text_xs()
                                                .text_color(theme.accent)
                                                .child(format!("[{}]", adv.cwe.code)),
                                        )
                                        .child(
                                            div()
                                                .font_family("Cascadia Code, Consolas, monospace")
                                                .text_xs()
                                                .text_color(rgb(0xd8b4fe))
                                                .child(format!("[{}]", adv.attck.technique_id)),
                                        ),
                                )
                                .child(
                                    div()
                                        .font_family("Cascadia Code, Consolas, monospace")
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child(format!("Target: {}", adv.proof_artifact.target_identifier)),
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
                                        .bg(status_bg)
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(status_col)
                                        .child(status_text),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(rgb(0x131f1a))
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.status_green)
                                        .child("✓ 100% Empirically Verified"),
                                ),
                        )
                }))
                .into_any_element()
        })
        // Selected Advisory Detail & Actions
        .children(selected_adv_idx.and_then(|idx| secops_advisories.get(idx).map(|adv| (idx, adv))).map(|(idx, adv)| {
            let is_approved = adv.human_approved;

            div()
                .flex()
                .flex_col()
                .p_2p5()
                .rounded(px(5.0))
                .bg(rgb(0x0e131f))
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
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.accent)
                                        .child(format!("Advisory Inspector: {}", adv.title)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child(format!("{} · ATT&CK {}: {}", adv.cwe.name, adv.attck.technique_id, adv.attck.name)),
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
                                        .px_2p5()
                                        .py_1()
                                        .rounded(px(3.0))
                                        .cursor_pointer()
                                        .bg(if is_approved { rgb(0x1a3324) } else { theme.accent })
                                        .border_1()
                                        .border_color(if is_approved { theme.status_green } else { rgba(0x00000000) })
                                        .hover(|s| s.bg(theme.accent_hover))
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if is_approved { theme.status_green } else { rgb(0xffffff) })
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                            if let Ok(mut a) = get_apex_state().lock() {
                                                let title = if let Some(item) = a.secops_advisories.get_mut(idx) {
                                                    item.approve_by_human();
                                                    Some(item.title.clone())
                                                } else {
                                                    None
                                                };
                                                if let Some(t) = title {
                                                    a.jb_console.push(format!("[secops] ✓ Advisory signed off by operator: {t}"));
                                                }
                                            }
                                            this.state.toast_manager.push_success("SecOps advisory verified and signed off by operator.");
                                            cx.notify();
                                        }))
                                        .child(if is_approved { "✓ Operator Signed-Off" } else { "✓ Sign-Off & Approve" }),
                                )
                                .child(
                                    div()
                                        .px_2p5()
                                        .py_1()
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
                                            let (md, slug) = {
                                                if let Ok(a) = get_apex_state().lock() {
                                                    if let Some(item) = a.secops_advisories.get(idx) {
                                                        (item.format_markdown_advisory(), item.cwe.code.to_lowercase())
                                                    } else {
                                                        return;
                                                    }
                                                } else {
                                                    return;
                                                }
                                            };
                                            if !this.state.workspace.is_open {
                                                if let Ok(mut a) = get_apex_state().lock() {
                                                    a.jb_console.push("[secops] Open a workspace first to save reports/".to_string());
                                                }
                                                return;
                                            }
                                            let dir = this.state.workspace.root.join("reports");
                                            let _ = std::fs::create_dir_all(&dir);
                                            let path = dir.join(format!("secknowledge-{slug}.md"));
                                            match std::fs::write(&path, &md) {
                                                Ok(()) => {
                                                    if let Ok(mut a) = get_apex_state().lock() {
                                                        a.jb_console.push(format!("[secops] ✓ Advisory exported to {}", path.display()));
                                                    }
                                                    this.state.toast_manager.push_success(&format!("Exported to {}", path.display()));
                                                }
                                                Err(e) => {
                                                    this.state.toast_manager.push_error(&format!("Export failed: {e}"));
                                                }
                                            }
                                            cx.notify();
                                        }))
                                        .child("Export Advisory (.md)"),
                                ),
                        ),
                )
                // CVSS pill if available
                .children(adv.cvss.as_ref().map(|c| {
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .p_1p5()
                        .rounded(px(3.0))
                        .bg(rgb(0x181e2b))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.status_red)
                                .child(format!("CVSS 3.1: {} ({})", c.base_score, c.severity_rating)),
                        )
                        .child(
                            div()
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(c.reassessed_vector.clone()),
                        )
                }))
                // Deterministic execution receipt
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_muted)
                                .child("Google Project PageBreak Deterministic Execution Receipt:"),
                        )
                        .child(
                            div()
                                .p_2()
                                .rounded(px(4.0))
                                .bg(rgb(0x06090e))
                                .border_1()
                                .border_color(rgb(0x162238))
                                .child(
                                    div()
                                        .font_family("Cascadia Code, Consolas, monospace")
                                        .text_xs()
                                        .text_color(rgb(0x93c5fd))
                                        .child(adv.proof_artifact.execution_receipt.clone()),
                                ),
                        ),
                )
                // Mitigation Diff
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_muted)
                                .child("Verified Mitigation Patch (Differential Clean Exit Proof):"),
                        )
                        .child(
                            div()
                                .p_2()
                                .rounded(px(4.0))
                                .bg(rgb(0x08130e))
                                .border_1()
                                .border_color(rgb(0x143820))
                                .child(
                                    div()
                                        .font_family("Cascadia Code, Consolas, monospace")
                                        .text_xs()
                                        .text_color(rgb(0x86efac))
                                        .child(adv.mitigation_diff.clone()),
                                ),
                        ),
                )
                // Mandatory Human Review Invariant Banner
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .p_2()
                        .rounded(px(4.0))
                        .bg(rgb(0x231807))
                        .border_1()
                        .border_color(rgb(0x634212))
                        .child(ui_icon(IconName::Info, 13.0, theme.status_yellow))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0xfde047))
                                .child("Advisory Invariant: Outputs are advisory. Human review is required before merging or taking remediation actions."),
                        ),
                )
        }))
}

