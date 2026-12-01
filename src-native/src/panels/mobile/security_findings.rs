use super::*;

pub(super) fn findings_list(
    findings: Vec<crate::panels::apex::SecretFinding>,
    total_findings: usize,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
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
                    div().flex_1().flex().justify_end().child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_full()
                            .text_xs()
                            .bg(if total_findings > 0 {
                                rgb(0xef4444u32)
                            } else {
                                theme.bg_sidebar
                            })
                            .text_color(rgb(0xffffffu32))
                            .child(total_findings.to_string()),
                    ),
                ),
        )
        .child(finding_rows(findings.clone(), theme, cx))
}

pub(super) fn finding_rows(
    findings: Vec<crate::panels::apex::SecretFinding>,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .id("security_findings_scroll")
        .flex()
        .flex_col()
        .gap_1()
        .max_h(px(200.0))
        .overflow_y_scroll()
        .children(if findings.is_empty() {
            vec![div()
                .text_xs()
                .text_color(theme.text_muted)
                .child("No findings yet: run an audit or exploit module to populate.")
                .into_any_element()]
        } else {
            findings
                .into_iter()
                .map(|f| finding_row(f, theme, cx).into_any_element())
                .collect()
        })
}

pub(super) fn finding_row(
    f: crate::panels::apex::SecretFinding,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let sev_color = |sev: &str| match sev {
        "Critical" => rgb(0xef4444u32),
        "High" => rgb(0xf97316u32),
        "Medium" => rgb(0xeab308u32),
        _ => rgb(0x22c55eu32),
    };
    let sev_clr = sev_color(f.severity);
    let rule_title = f.rule.clone();
    let file_loc = format!("{}:{}", f.file, f.line);
    let snippet_text = f.snippet.clone();
    let prompt_msg = format!(
        "@Security Analyze mobile vulnerability finding '{}' in {} (Code: {})",
        rule_title, file_loc, snippet_text
    );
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
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| {
                this.state.set_agent_mode("Security");
                this.state.layout.right_open = true;
                this.state.layout.right_tab = crate::state::RightSidebarTab::AgentChat;
                this.state.chat.composer = prompt_msg.clone();
                this.state.toast_manager.push_info(&format!(
                    "Routing finding '{}' to Security Agent",
                    rule_title
                ));
                cx.notify();
            }),
        )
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
}
