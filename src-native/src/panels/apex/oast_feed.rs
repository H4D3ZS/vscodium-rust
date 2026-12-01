use super::*;

pub(super) fn oast_interactions(
    oast_tab: &OastTabState,
    interactions: &[::engine::oast::Interaction],
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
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
                        .map(|i| interaction_row(i, oast_tab.expanded, theme, cx).into_any_element())
                        .collect()
                })
}

pub(super) fn interaction_row(
    i: &::engine::oast::Interaction,
    expanded_id: Option<u64>,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let expanded = expanded_id == Some(i.id);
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
                        .text_xs()
                        .opacity(0.6)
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
}
