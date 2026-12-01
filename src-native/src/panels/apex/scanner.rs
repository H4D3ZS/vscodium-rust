use super::*;

pub(super) fn render_scanner_tab(
    _state: &HadesNativeState,
    findings: &[SecretFinding],
    scanned: usize,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2p5()
        // Scanner Header & Action
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .p_2p5()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("Workspace Secret Audit"),
                        )
                        .child(div().text_xs().text_color(theme.text_muted).child(format!(
                            "{scanned} files inspected • {} findings",
                            findings.len()
                        ))),
                )
                .child(
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(theme.accent)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.accent_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                let root = this.state.workspace.root.clone();
                                trigger_workspace_scan(root);
                                this.state.toast_manager.push_info("Workspace Secret Audit started in background...");
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .child("Run Scan"),
                        ),
                ),
        )
        // Findings List
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .children(findings.iter().map(|f| {
                    let sev_color = match f.severity {
                        "Critical" => theme.status_red,
                        "High" => theme.status_yellow,
                        _ => theme.accent,
                    };

                    div()
                        .flex()
                        .flex_col()
                        .p_2p5()
                        .rounded(px(6.0))
                        .bg(theme.bg_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .gap_1()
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
                                        .child(f.rule.clone()),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(theme.bg_raised)
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(sev_color)
                                        .child(f.severity),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(format!("{}:{}", f.file, f.line)),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(rgb(0x0e1014))
                                .text_xs()
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_color(theme.text_muted)
                                .child(f.snippet.clone()),
                        )
                })),
        )
}

