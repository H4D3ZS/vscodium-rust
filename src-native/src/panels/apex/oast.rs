use super::*;

pub(super) fn render_oast_tab(
    state: &HadesNativeState,
    oast_tab: &OastTabState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let status = ::engine::oast::status();
    let interactions = ::engine::oast::poll(None);
    let _ = state;

    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(oast_controls(oast_tab, &status, theme, cx))
        .children((!oast_tab.payloads.is_empty()).then(|| oast_payload_list(oast_tab, &interactions, theme, cx)))
        .child(oast_interactions(oast_tab, &interactions, theme, cx))
        .into_any_element()
}


fn oast_interactions(oast_tab: &OastTabState, interactions: &[::engine::oast::Interaction], theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
                .flex()
                .flex_col()
                .flex_1()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .children(if interactions.is_empty() {
                    vec![div()
                        .p_4()
                        .text_xs()
                        .opacity(0.5)
                        .text_color(theme.text_muted)
                        .child(
                            "No callbacks yet. Interactions appear here the moment a target reaches your payload.",
                        )
                        .into_any_element()]
                } else {
                    interactions
                        .iter()
                        .take(100)
                        .map(|i| {
                            let expanded = oast_tab.expanded == Some(i.id);
                            div()
                                .flex()
                                .flex_col()
                                .px_3()
                                .py_1p5()
                                .border_b_1()
                                .border_color(theme.border_subtle)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .bg(if expanded {
                                    theme.bg_hover
                                } else {
                                    rgba(0x00000000)
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener({
                                        let id = i.id;
                                        move |_this, _event, _window, cx| {
                                            if let Ok(mut a) = get_apex_state().lock() {
                                                a.oast.expanded = if a.oast.expanded == Some(id) {
                                                    None
                                                } else {
                                                    Some(id)
                                                };
                                            }
                                            cx.notify();
                                        }
                                    }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .text_xs()
                                        .child(
                                            div()
                                                .w(px(36.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.status_green)
                                                .child(i.protocol.to_uppercase()),
                                        )
                                        .child(
                                            div()
                                                .w(px(44.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child(i.method.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .overflow_hidden()
                                                .text_xs()
                                                .text_color(theme.text_primary)
                                                .child(div().truncate().child(i.path.clone())),
                                        )
                                        .child(
                                            div()
                                                .text_xs().opacity(0.6)
                                                .text_color(theme.text_subtle)
                                                .child(i.remote_addr.clone()),
                                        ),
                                )
                                .children(expanded.then(|| {
                                    div()
                                        .mt_1p5()
                                        .p_2()
                                        .rounded(px(4.0))
                                        .bg(rgb(0x0e1014))
                                        .font_family("Cascadia Code, Consolas, monospace")
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child(i.raw_head.clone())
                                }))
                                .into_any_element()
                        })
                        .collect()
                })
}

fn oast_payload_list(oast_tab: &OastTabState, interactions: &[::engine::oast::Interaction], theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
            div()
                .id("oast_payloads_scroll")
                .flex()
                .flex_col()
                .p_2p5()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .gap_1()
                .max_h(px(120.0))
                .overflow_y_scroll()
                .children(oast_tab.payloads.iter().map(|p| {
                    let hits = interactions
                        .iter()
                        .filter(|i| i.token == p.token)
                        .count();
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .text_xs()
                        .child(
                            div()
                                .w(px(40.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if hits > 0 {
                                    theme.status_green
                                } else {
                                    theme.text_muted
                                })
                                .child(if hits > 0 {
                                    format!(" {hits}")
                                } else {
                                    "· 0".to_string()
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child(div().truncate().child(p.http_url.clone())),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .border_1()
                                .border_color(theme.border_subtle)
                                .hover(|s| s.bg(theme.bg_hover))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener({
                                        let url = p.http_url.clone();
                                        move |_this, _event, _window, cx| {
                                            cx.write_to_clipboard(
                                                ClipboardItem::new_string(url.clone()),
                                            );
                                            if let Ok(mut a) = get_apex_state().lock() {
                                                a.oast.copied = url.clone();
                                            }
                                            cx.notify();
                                        }
                                    }),
                                )
                                .child(if oast_tab.copied == p.http_url {
                                    "Copied"
                                } else {
                                    "Copy"
                                }),
                        )
                        .into_any_element()
                }))
        
}

fn oast_controls(oast_tab: &OastTabState, status: &::engine::oast::OastStatus, theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
                .flex()
                .flex_col()
                .p_2p5()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .gap_1p5()
                .child(oast_server_row(&status, theme, cx))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(if status.running {
                            div()
                                .px_3()
                                .py_1()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(rgb(0x0e639c))
                                .hover(|s| s.opacity(0.85))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        if let Ok(mut a) = get_apex_state().lock() {
                                            let payload = ::engine::oast::register();
                                            a.oast.payloads.insert(0, payload);
                                            a.oast.payloads.truncate(20);
                                        }
                                        cx.notify();
                                    }),
                                )
                                .child("New Payload")
                                .into_any_element()
                        } else {
                            div()
                                .px_3()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_raised)
                                .opacity(0.5)
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_muted)
                                .child("New Payload")
                                .into_any_element()
                        })
                        .child(
                            div()
                                .px_3()
                                .py_1()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .border_1()
                                .border_color(theme.border_subtle)
                                .hover(|s| s.bg(theme.bg_hover))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        ::engine::oast::clear();
                                        cx.notify();
                                    }),
                                )
                                .child("Clear hits"),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .opacity(0.55)
                        .text_color(theme.text_muted)
                        .child(
                            "Mint a payload, inject the URL into the target (SSRF, RCE, XXE, blind XSS). A callback here confirms a blind vuln. Set a reachable public host/LAN IP if the target isn't local.",
                        ),
                )
                .children((!oast_tab.error.is_empty()).then(|| {
                    div()
                        .text_xs()
                        .text_color(rgb(0xf87171))
                        .child(oast_tab.error.clone())
                }))
}

fn oast_server_row(status: &::engine::oast::OastStatus, theme: &Th, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            div()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_input)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .text_xs()
                                .font_family("Cascadia Code, Consolas, monospace")
                                .text_color(if status.running {
                                    theme.text_muted
                                } else {
                                    theme.text_primary
                                })
                                .child(format!("{}", status.port.max(8889))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_input)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .text_xs()
                                .truncate()
                                .text_color(theme.text_primary)
                                .child(if status.public_host.is_empty() {
                                    "public host / LAN IP / collab domain".to_string()
                                } else {
                                    status.public_host.clone()
                                }),
                        )
                        .child(oast_toggle_button(status, cx))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(if status.running {
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1p5()
                                        .text_xs()
                                        .text_color(theme.status_green)
                                        .child(format!("● live :{}", status.port))
                                        .into_any_element()
                                } else {
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1p5()
                                        .text_xs()
                                        .opacity(0.5)
                                        .text_color(theme.text_muted)
                                        .child("○ stopped")
                                        .into_any_element()
                                })
                                .child(format!("· {} hits", status.interaction_count)),
                        )
}

fn oast_toggle_button(status: &::engine::oast::OastStatus, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    if status.running {
                            div()
                                .px_3()
                                .py_1()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(rgb(0xb91c1c))
                                .hover(|s| s.opacity(0.85))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        ::engine::oast::stop();
                                        cx.notify();
                                    }),
                                )
                                .child("Stop")
                                .into_any_element()
                        } else {
                            div()
                                .px_3()
                                .py_1()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(rgb(0x0e639c))
                                .hover(|s| s.opacity(0.85))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _event, _window, cx| {
                                        std::thread::Builder::new()
                                            .name("oast-start".to_string())
                                            .spawn(|| {
                                                let rt = tokio::runtime::Builder::new_current_thread()
                                                    .enable_all()
                                                    .build();
                                                if let Ok(rt) = rt {
                                                    let _ = rt.block_on(async {
                                                        ::engine::oast::start(8889, None).await
                                                    });
                                                }
                                            })
                                            .ok();
                                        cx.notify();
                                    }),
                                )
                                .child("Start OAST")
                                .into_any_element()
                        }
}
