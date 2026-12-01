use super::*;

pub(super) fn jb_device_card(
    dev: Option<IPhoneDeviceInfo>,
    is_scanning: bool,
    tunnel_reachable: bool,
    target_app_id: Option<String>,
    frida_ready: bool,
    go_ios_ready: bool,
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
        .border_color(if dev.is_some() {
            theme.border_subtle
        } else {
            rgb(0xef4444).opacity(0.35)
        })
        .gap_2()
        .child(jb_device_row(&dev, is_scanning, theme, cx))
        // Row 2: Toolchain & Diagnostics Badges
        .child(jb_toolchain_badges(
            tunnel_reachable,
            target_app_id,
            frida_ready,
            go_ios_ready,
            theme,
        ))
}

pub(super) fn badge(label: &'static str, value: impl IntoElement, theme: &Th) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .rounded(px(4.0))
        .bg(theme.bg_raised)
        .child(div().text_xs().text_color(theme.text_muted).child(label))
        .child(value)
}

pub(super) fn ready_text(ok: bool, good: &'static str, bad: &'static str) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(if ok { rgb(0x4ade80) } else { rgb(0xf87171) })
        .child(if ok { good } else { bad })
}

pub(super) fn jb_toolchain_badges(
    tunnel_reachable: bool,
    target_app_id: Option<String>,
    frida_ready: bool,
    go_ios_ready: bool,
    theme: &Th,
) -> impl IntoElement {
    let ssh = div()
        .font_family("Cascadia Code, Consolas, monospace")
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(if tunnel_reachable {
            rgb(0x4ade80)
        } else {
            theme.text_muted
        })
        .child(if tunnel_reachable {
            "✓ Online"
        } else {
            "Closed (unreachable)"
        });
    let target = div()
        .font_family("Cascadia Code, Consolas, monospace")
        .text_xs()
        .text_color(theme.accent)
        .child(target_app_id.unwrap_or_else(|| "None selected".to_string()));
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap_2()
        .child(badge(
            "go-ios:",
            ready_text(go_ios_ready, "✓ ready", "✕ missing (ios.exe)"),
            theme,
        ))
        .child(badge(
            "Frida:",
            ready_text(frida_ready, "✓ ready", "missing (pip install frida-tools)"),
            theme,
        ))
        .child(badge("SSH :2222:", ssh, theme))
        .child(badge("Target App:", target, theme))
}

pub(super) fn jb_device_row(
    dev: &Option<IPhoneDeviceInfo>,
    is_scanning: bool,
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
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(icon_14(IconName::Smartphone, if dev.is_some() { theme.accent } else { rgb(0xef4444) }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if dev.is_some() { theme.text_primary } else { rgb(0xef4444) })
                                                .child(if let Some(ref d) = dev {
                                                    format!("{} — {}", d.name, d.model)
                                                } else {
                                                    "iPhone Disconnected (USB Unplugged / Trust Dialog Pending)".to_string()
                                                })
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.text_subtle)
                                                .child(if let Some(ref d) = dev {
                                                    format!("iOS {} • {} • {}", d.ios_version, d.connection, d.udid)
                                                } else {
                                                    "Connect iPhone via USB cable, tap 'Trust This Computer', and click 'Scan Mux'".to_string()
                                                })
                                        )
                                )
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(theme.bg_raised)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .cursor_pointer()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _e, _w, cx| {
                                            trigger_device_refresh();
                                            this.state.toast_manager.push_info("Probing USB mux for iOS devices & apps...");
                                            cx.notify();
                                        }))
                                        .child("Scan Mux")
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(if dev.is_some() { rgb(0x052e16) } else { rgb(0x381010) })
                                        .border_1()
                                        .border_color(if dev.is_some() { rgb(0x15803d) } else { rgb(0x7f1d1d) })
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if is_scanning {
                                            theme.status_yellow
                                        } else if dev.is_some() {
                                            rgb(0x4ade80)
                                        } else {
                                            rgb(0xf87171)
                                        })
                                        .child(if is_scanning { "SCANNING..." } else if dev.is_some() { "CONNECTED" } else { "DISCONNECTED" })
                                )
                        )
}
