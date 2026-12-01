use super::*;

pub(super) fn advisory_detail(
    idx: usize,
    adv: &crate::engine::tartarus::SecOpsAdvisory,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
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
                .child(advisory_header_actions(idx, adv, is_approved, theme, cx))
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
                .child(advisory_receipt(adv, theme))
                // Mitigation Diff
                .child(advisory_diff(adv, theme))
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
}

pub(super) fn advisory_header_actions(
    idx: usize,
    adv: &crate::engine::tartarus::SecOpsAdvisory,
    is_approved: bool,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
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
                .child(div().text_xs().text_color(theme.text_muted).child(format!(
                    "{} · ATT&CK {}: {}",
                    adv.cwe.name, adv.attck.technique_id, adv.attck.name
                ))),
        )
        .child(advisory_approve_button(is_approved, idx, theme, cx))
}

pub(super) fn advisory_approve_button(
    is_approved: bool,
    idx: usize,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1p5()
        .child(advisory_sign_button(is_approved, idx, theme, cx))
        .child(advisory_reject_button(idx, theme, cx))
}

pub(super) fn advisory_diff(
    adv: &crate::engine::tartarus::SecOpsAdvisory,
    theme: &Th,
) -> impl IntoElement {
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
        )
}

pub(super) fn advisory_receipt(
    adv: &crate::engine::tartarus::SecOpsAdvisory,
    theme: &Th,
) -> impl IntoElement {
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
        )
}

pub(super) fn advisory_reject_button(
    idx: usize,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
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
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _event, _window, cx| {
                let (md, slug) = {
                    if let Ok(a) = get_apex_state().lock() {
                        if let Some(item) = a.secops_advisories.get(idx) {
                            (
                                item.format_markdown_advisory(),
                                item.cwe.code.to_lowercase(),
                            )
                        } else {
                            return;
                        }
                    } else {
                        return;
                    }
                };
                if !this.state.workspace.is_open {
                    if let Ok(mut a) = get_apex_state().lock() {
                        a.jb_console
                            .push("[secops] Open a workspace first to save reports/".to_string());
                    }
                    return;
                }
                let dir = this.state.workspace.root.join("reports");
                let _ = std::fs::create_dir_all(&dir);
                let path = dir.join(format!("secknowledge-{slug}.md"));
                match std::fs::write(&path, &md) {
                    Ok(()) => {
                        if let Ok(mut a) = get_apex_state().lock() {
                            a.jb_console.push(format!(
                                "[secops] ✓ Advisory exported to {}",
                                path.display()
                            ));
                        }
                        this.state
                            .toast_manager
                            .push_success(&format!("Exported to {}", path.display()));
                    }
                    Err(e) => {
                        this.state
                            .toast_manager
                            .push_error(&format!("Export failed: {e}"));
                    }
                }
                cx.notify();
            }),
        )
        .child("Export Advisory (.md)")
}

pub(super) fn advisory_sign_button(
    is_approved: bool,
    idx: usize,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .px_2p5()
        .py_1()
        .rounded(px(3.0))
        .cursor_pointer()
        .bg(if is_approved {
            rgb(0x1a3324)
        } else {
            theme.accent
        })
        .border_1()
        .border_color(if is_approved {
            theme.status_green
        } else {
            rgba(0x00000000)
        })
        .hover(|s| s.bg(theme.accent_hover))
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(if is_approved {
            theme.status_green
        } else {
            rgb(0xffffff)
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _event, _window, cx| {
                if let Ok(mut a) = get_apex_state().lock() {
                    let title = if let Some(item) = a.secops_advisories.get_mut(idx) {
                        item.approve_by_human();
                        Some(item.title.clone())
                    } else {
                        None
                    };
                    if let Some(t) = title {
                        a.jb_console
                            .push(format!("[secops] ✓ Advisory signed off by operator: {t}"));
                    }
                }
                this.state
                    .toast_manager
                    .push_success("SecOps advisory verified and signed off by operator.");
                cx.notify();
            }),
        )
        .child(if is_approved {
            "✓ Operator Signed-Off"
        } else {
            "✓ Sign-Off & Approve"
        })
}
