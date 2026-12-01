use super::*;
use ::engine::domain::security::intercept_proxy;

pub(super) fn render_intercept_tab(
    apex: &ApexState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let st = intercept_proxy::status();
    let flows = intercept_proxy::list_flows(40);
    let notice = &apex.intercept_notice;
    let notice_line: String = if notice.is_empty() {
        "Start the proxy, then send traffic through it.".to_string()
    } else {
        notice.clone()
    };
    let lan = lan_ip();

    let status_color = if st.running {
        theme.status_green
    } else {
        theme.text_muted
    };
    let status_label = if st.running {
        format!("LISTENING :{}", st.port)
    } else {
        "STOPPED".to_string()
    };

    div()
        .flex()
        .flex_col()
        .gap_3()
        // Control bar
        .child(control_bar(&st, status_color, &status_label, theme, cx))
        // Notice line (start/stop/replay results)
        .child(notice_bar(&notice_line, theme))
        // Device pairing hint
        .child(pairing_hint(&st, lan, theme))
        // Flow list
        .child(flow_list(flows, theme, cx))
}

fn pairing_hint(
    st: &intercept_proxy::ProxyStatus,
    lan: Option<std::net::IpAddr>,
    theme: &Th,
) -> impl IntoElement {
    div()
                .flex()
                .flex_col()
                .gap_1()
                .p_2p5()
                .rounded(px(4.0))
                .bg(theme.bg_raised)
                .border_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(ui_icon(IconName::Globe, 12.0, theme.accent))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("Point a client or device at the proxy"),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(format!(
                            "Desktop / emulator: http://{}:{}   ·   captures plaintext HTTP; \
                             HTTPS is tunneled and metadata-only (no cert install yet)",
                            lan.map(|ip| ip.to_string()).unwrap_or_else(|| "127.0.0.1".into()),
                            st.port
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(format!(
                            "Android:   adb reverse tcp:{} tcp:{}   then set the phone's HTTP proxy to 127.0.0.1:{}",
                            st.port, st.port, st.port
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(format!(
                            "iOS (USB): forward :{} over go-ios/iproxy, then set the phone's HTTP proxy to 127.0.0.1:{}",
                            st.port, st.port
                        )),
                )
}

fn notice_bar(notice_line: &str, theme: &Th) -> impl IntoElement {
    div()
        .px_2p5()
        .py_1p5()
        .rounded(px(4.0))
        .bg(theme.bg_raised)
        .border_1()
        .border_color(theme.border_subtle)
        .text_xs()
        .text_color(theme.text_subtle)
        .child(notice_line.to_string())
}

fn control_bar(
    st: &intercept_proxy::ProxyStatus,
    status_color: Rgba,
    status_label: &str,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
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
                .flex_row()
                .items_center()
                .gap_2()
                .child(status_dot(status_color))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("API Intercept"),
                        )
                        .child(div().text_xs().text_color(theme.text_subtle).child(format!(
                            "{status_label}  ·  {} flows captured",
                            st.flow_count
                        ))),
                ),
        )
        .child(control_buttons(st, theme, cx))
}

fn control_buttons(
    st: &intercept_proxy::ProxyStatus,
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
                .px_2()
                .py_1()
                .rounded(px(3.0))
                .cursor_pointer()
                .bg(theme.bg_raised)
                .border_1()
                .border_color(theme.border_subtle)
                .hover(|s| s.bg(theme.bg_hover))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_muted)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_this, _e, _w, cx| {
                        proxy_clear();
                        cx.notify();
                    }),
                )
                .child("Clear"),
        )
        .child(
            div()
                .px_2()
                .py_1()
                .rounded(px(3.0))
                .cursor_pointer()
                .bg(theme.bg_raised)
                .border_1()
                .border_color(theme.border_subtle)
                .hover(|s| s.bg(theme.bg_hover))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_muted)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_this, _e, _w, cx| cx.notify()),
                )
                .child("Refresh"),
        )
        .child(
            div()
                .px_2()
                .py_1()
                .rounded(px(3.0))
                .cursor_pointer()
                .bg(if st.running {
                    rgb(0x7f1d1d)
                } else {
                    theme.accent
                })
                .hover(|s| {
                    s.bg(if st.running {
                        rgb(0x991b1b)
                    } else {
                        theme.accent_hover
                    })
                })
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_this, _e, _w, cx| {
                        if intercept_proxy::status().running {
                            proxy_stop();
                        } else {
                            proxy_start(8080);
                        }
                        cx.notify();
                    }),
                )
                .child(if st.running { "Stop" } else { "Start" }),
        )
}
