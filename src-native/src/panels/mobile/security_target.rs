use super::*;

pub(super) fn target_card(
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
        .child(target_actions(
            connected,
            target_audit.clone(),
            udid_audit.clone(),
            theme,
            cx,
        ))
}

pub(super) fn target_actions(
    connected: bool,
    target_audit: String,
    udid_audit: String,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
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
    )
}
