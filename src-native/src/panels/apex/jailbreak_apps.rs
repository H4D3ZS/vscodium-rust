use super::*;

pub(super) fn jb_apps_card(
    tunnel_port: u16,
    apps_list: Vec<IPhoneAppInfo>,
    dev_udid: String,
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
                        .child("On-device Applications (Live go-ios Inventory)"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(format!("{} apps detected", apps_list.len())),
                ),
        )
        .child(
            div().flex().flex_col().gap_1p5().children(
                apps_list
                    .into_iter()
                    .map(|app| jb_app_row(app, tunnel_port, dev_udid.clone(), theme, cx)),
            ),
        )
}

pub(super) fn jb_app_row(
    app: IPhoneAppInfo,
    tunnel_port: u16,
    dev_udid: String,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let pkg = app.bundle_id.clone();
    let name = app.display_name.clone();
    let ver = app.version.clone();
    let app_type = app.app_type.clone();
    let allows_arbitrary = app.allows_arbitrary_loads;
    let schemes_count = app.schemes.len();
    let dev_udid_app = dev_udid.clone();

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
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .text_xs()
                                .font_family("Cascadia Code, Consolas, monospace")
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(pkg.clone()),
                        )
                        .children(if allows_arbitrary {
                            Some(
                                div()
                                    .px_1()
                                    .py_0p5()
                                    .rounded(px(2.0))
                                    .bg(theme.status_yellow.opacity(0.2))
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.status_yellow)
                                    .child("ATS Insecure"),
                            )
                        } else {
                            None
                        })
                        .children(if schemes_count > 0 {
                            Some(
                                div()
                                    .px_1()
                                    .py_0p5()
                                    .rounded(px(2.0))
                                    .bg(theme.accent.opacity(0.15))
                                    .text_xs()
                                    .text_color(theme.accent)
                                    .child(format!("{schemes_count} schemes")),
                            )
                        } else {
                            None
                        }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(format!("{name} • v{ver} • {app_type}")),
                ),
        )
        .child(jb_app_actions(
            pkg.clone(),
            dev_udid_app.clone(),
            tunnel_port,
            theme,
            cx,
        ))
}

pub(super) fn jb_app_actions(
    pkg: String,
    dev_udid_app: String,
    tunnel_port: u16,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        // Analyze in APEX
        .child({
            let pkg_for_audit = pkg.clone();
            div()
                .px_2()
                .py_1()
                .rounded(px(3.0))
                .bg(theme.accent)
                .hover(|s| s.bg(theme.accent_hover))
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .cursor_pointer()
                .child("Analyze in APEX")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event, _window, cx| {
                        let count = analyze_app_in_apex(&pkg_for_audit);
                        if let Ok(mut a) = get_apex_state().lock() {
                            a.active_tab = ApexSubTab::Scanner;
                        }
                        this.state.layout.activity =
                            crate::domain::layout::ActivityTab::ApexSecurity;
                        this.state.toast_manager.push_success(&format!(
                            "Audited {pkg_for_audit}: imported {count} findings into APEX Scanner"
                        ));
                        cx.notify();
                    }),
                )
        })
        // Trace (Frida)
        .child({
            let pkg_for_frida = pkg.clone();
            div()
                .px_1p5()
                .py_1()
                .rounded(px(3.0))
                .bg(theme.bg_card)
                .hover(|s| s.bg(theme.bg_hover))
                .border_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .text_color(theme.text_primary)
                .cursor_pointer()
                .child("Trace")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event, _window, cx| {
                        run_frida_scan_background(pkg_for_frida.clone(), "trace_objc");
                        this.state
                            .toast_manager
                            .push_info(&format!("Live tracing ObjC calls for {pkg_for_frida}"));
                        cx.notify();
                    }),
                )
        })
        // Dump IPA
        .child({
            let pkg_for_dump = pkg.clone();
            let dev_udid_d = dev_udid_app.clone();
            div()
                .px_1p5()
                .py_1()
                .rounded(px(3.0))
                .bg(theme.bg_card)
                .hover(|s| s.bg(theme.bg_hover))
                .border_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .text_color(theme.text_primary)
                .cursor_pointer()
                .child("Dump")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event, _window, cx| {
                        dump_ipa_background(dev_udid_d.clone(), pkg_for_dump.clone(), tunnel_port);
                        this.state
                            .toast_manager
                            .push_info(&format!("Dumping {pkg_for_dump} to .ipa"));
                        cx.notify();
                    }),
                )
        })
}
