use super::*;

pub(super) fn cairn_card(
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
        .border_color(if cairn_server_ok {
            rgb(0x22c55e44)
        } else {
            theme.border_subtle
        })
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
                                .bg(if cairn_server_ok {
                                    rgb(0x22c55e22)
                                } else {
                                    rgb(0xef444422)
                                })
                                .text_color(if cairn_server_ok {
                                    rgb(0x22c55e)
                                } else {
                                    rgb(0xef4444)
                                })
                                .child(if cairn_server_ok {
                                    "Ready (:8000)"
                                } else {
                                    "Server Offline"
                                }),
                        ),
                )
                .child(
                    div().flex().flex_row().items_center().gap_1().child(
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
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    crate::panels::apex::launch_cairn_server_background();
                                    this.state
                                        .toast_manager
                                        .push_info("Launching Cairn server on port 8000...");
                                    cx.notify();
                                }),
                            ),
                    ),
                ),
        )
        .child(cairn_actions(
            target_audit.clone(),
            cairn_audit_running,
            cairn_project_id.clone(),
            cairn_findings_count,
            theme,
            cx,
        ))
}

pub(super) fn cairn_actions(
    target_audit: String,
    cairn_audit_running: bool,
    cairn_project_id: Option<String>,
    cairn_findings_count: usize,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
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
                        )
}
