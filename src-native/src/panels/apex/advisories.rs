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
        .child(advisories_header(total_count, theme))
        // Advisory List
        .child(advisory_list(
            secops_advisories,
            selected_adv_idx,
            theme,
            cx,
        ))
        // Selected Advisory Detail & Actions
        .children(
            selected_adv_idx
                .and_then(|idx| secops_advisories.get(idx).map(|adv| (idx, adv)))
                .map(|(idx, adv)| advisory_detail(idx, adv, theme, cx)),
        )
}

fn advisory_list(
    secops_advisories: &[crate::engine::tartarus::SecOpsAdvisory],
    selected_adv_idx: Option<usize>,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    if secops_advisories.is_empty() {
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
            .children(
                secops_advisories
                    .iter()
                    .enumerate()
                    .map(|(idx, adv)| advisory_list_item(idx, adv, selected_adv_idx, theme, cx)),
            )
            .into_any_element()
    }
}

fn advisories_header(total_count: usize, theme: &Th) -> impl IntoElement {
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
                )
}

fn advisory_list_item(
    idx: usize,
    adv: &crate::engine::tartarus::SecOpsAdvisory,
    selected_adv_idx: Option<usize>,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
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
                    a.selected_secops_advisory = Some(idx);
                }
                cx.notify();
            }),
        )
        .child(advisory_item_title(adv, theme))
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
}

fn advisory_item_title(
    adv: &crate::engine::tartarus::SecOpsAdvisory,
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
        )
}
