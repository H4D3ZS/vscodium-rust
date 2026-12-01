use ::engine::domain::security::intercept_proxy;
use super::*;

pub(super) fn render_repeater_tab(
    apex: &ApexState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {


    let st = intercept_proxy::status();
    let flows = intercept_proxy::list_flows(40);
    let notice = apex.intercept_notice.clone();

    div()
        .flex()
        .flex_col()
        .gap_3()
        // Header card
        .child(repeater_header(&st, theme, cx))
        // Notice line (replay results land here)
        .child(repeater_notice(notice, theme))
        // Flow list
        .child(repeater_flow_list(flows, theme, cx))
}


fn repeater_flow_list(flows: Vec<intercept_proxy::Flow>, theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    if flows.is_empty() {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .py_4()
                    .px_2()
                    .text_xs()
                    .text_color(theme.text_subtle)
                    .child("No flows captured yet.")
                    .child("Open the API Intercept tab, start the proxy, and drive the target app to build a replay queue.")
            } else {
                div().flex().flex_col().gap_1p5().children(
                    flows.into_iter().map(|f| repeater_flow_row(f, theme, cx)),
                )
            }
}

fn repeater_notice(notice: String, theme: &Th) -> impl IntoElement {
    if notice.is_empty() {
                div()
            } else {
                div()
                    .px_2p5()
                    .py_1p5()
                    .rounded(px(4.0))
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .text_xs()
                    .text_color(theme.text_subtle)
                    .child(notice)
            }
}

fn repeater_header(st: &intercept_proxy::ProxyStatus, theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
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
                        .child(status_dot(if st.running { theme.status_green } else { theme.text_muted }))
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
                                        .child("Repeater"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child(format!(
                                            "Resend captured request flows  ·  {} in proxy buffer",
                                            st.flow_count
                                        )),
                                ),
                        ),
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
                        .on_mouse_down(MouseButton::Left, cx.listener(|_this, _e, _w, cx| cx.notify()))
                        .child("Refresh"),
                )
}

fn repeater_flow_row(f: intercept_proxy::Flow, theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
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
                        let body_preview: String = short_body(&f.req_body_preview);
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
                                if f.intercepted && !body_preview.is_empty() {
                                    div()
                                        .p_1p5()
                                        .rounded(px(4.0))
                                        .bg(theme.bg_input)
                                        .font_family("Cascadia Code, Consolas, monospace")
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child(body_preview)
                                } else {
                                    div()
                                },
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
                                                    .text_xs()
                                                    .text_color(theme.text_muted)
                                                    .child(format!(
                                                        "↑{} ↓{} {}ms",
                                                        fmt_bytes(f.bytes_up),
                                                        fmt_bytes(f.bytes_down),
                                                        f.duration_ms
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded(px(3.0))
                                            .cursor_pointer()
                                            .bg(theme.accent)
                                            .hover(|s| s.bg(theme.accent_hover))
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(0xffffff))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |_this, _e, _w, cx| {
                                                    proxy_replay(f.id);
                                                    cx.notify();
                                                }),
                                            )
                                            .child("Replay"),
                                    ),
                            )
                    
}
