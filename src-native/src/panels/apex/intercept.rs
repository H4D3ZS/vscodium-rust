use super::*;

pub(super) fn render_intercept_tab(
    apex: &ApexState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    use ::engine::domain::security::intercept_proxy;

    let st = intercept_proxy::status();
    let flows = intercept_proxy::list_flows(40);
    let notice = &apex.intercept_notice;
    let notice_line: String = if notice.is_empty() {
        "Start the proxy, then send traffic through it.".to_string()
    } else {
        notice.clone()
    };
    let lan = lan_ip();

    let status_color = if st.running { theme.status_green } else { theme.text_muted };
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
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child(format!(
                                            "{status_label}  ·  {} flows captured",
                                            st.flow_count
                                        )),
                                ),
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
                                .bg(if st.running { rgb(0x7f1d1d) } else { theme.accent })
                                .hover(|s| s.bg(if st.running { rgb(0x991b1b) } else { theme.accent_hover }))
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
                        ),
                ),
        )
        // Notice line (start/stop/replay results)
        .child(
            div()
                .px_2p5()
                .py_1p5()
                .rounded(px(4.0))
                .bg(theme.bg_raised)
                .border_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .text_color(theme.text_subtle)
                .child(notice_line),
        )
        // Device pairing hint
        .child(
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
                ),
        )
        // Flow list
        .child(
            if flows.is_empty() {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .py_4()
                    .text_xs()
                    .text_color(theme.text_subtle)
                    .child("No flows captured yet.")
                    .child("Run the proxy and drive the target app; plaintext HTTP requests will show up here.")
            } else {
                div().flex().flex_col().gap_1p5().children(
                    flows.into_iter().map(|f| {
                        let m_color = match f.method.as_str() {
                            "POST" | "PUT" | "PATCH" => rgb(0x60a5fa),
                            "GET" | "HEAD" => theme.status_green,
                            "DELETE" => rgb(0xef4444),
                            _ => theme.status_yellow,
                        };
                        let s_color = match f.status {
                            200..=299 => theme.status_green,
                            300..=399 => theme.status_yellow,
                            400..=599 => rgb(0xef4444),
                            _ => theme.text_muted,
                        };
                        let url_short: String = if f.url.chars().count() > 88 {
                            f.url.chars().take(88).collect::<String>() + "…"
                        } else {
                            f.url.clone()
                        };
                        div()
                            .flex()
                            .flex_col()
                            .p_2()
                            .rounded(px(4.0))
                            .bg(theme.bg_raised)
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
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded(px(3.0))
                                                    .bg(theme.bg_card)
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(m_color)
                                                    .child(f.method.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.text_primary)
                                                    .child(url_short),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(s_color)
                                            .child(f.status.to_string()),
                                    ),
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
                                                    .text_xs()
                                                    .text_color(theme.text_subtle)
                                                    .child(f.host.clone()),
                                            )
                                            .child(
                                                div()
                                                    .px_1()
                                                    .py_0p5()
                                                    .rounded(px(3.0))
                                                    .bg(theme.bg_card)
                                                    .text_xs()
                                                    .text_color(if f.intercepted {
                                                        theme.status_green
                                                    } else {
                                                        theme.text_muted
                                                    })
                                                    .child(if f.intercepted {
                                                        "cleartext"
                                                    } else {
                                                        "CONNECT tunnel"
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.text_muted)
                                                    .child(format!(
                                                        "↑{} ↓{} {}ms",
                                                        fmt_bytes(f.bytes_up),
                                                        fmt_bytes(f.bytes_down),
                                                        f.duration_ms
                                                    )),
                                            )
                                            .child(
                                                if f.intercepted && f.method != "CONNECT" {
                                                    div()
                                                        .px_1p5()
                                                        .py_0p5()
                                                        .rounded(px(3.0))
                                                        .cursor_pointer()
                                                        .bg(theme.bg_card)
                                                        .border_1()
                                                        .border_color(theme.border_subtle)
                                                        .hover(|s| s.bg(theme.bg_hover))
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(theme.accent)
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            cx.listener(move |_this, _e, _w, cx| {
                                                                proxy_replay(f.id);
                                                                cx.notify();
                                                            }),
                                                        )
                                                        .child("Replay")
                                                        .into_any_element()
                                                } else {
                                                    div().into_any_element()
                                                },
                                            ),
                                    ),
                            )
                    }),
                )
            },
        )
}

