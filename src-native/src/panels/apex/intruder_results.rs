use super::*;

pub(super) fn intruder_results(
    anomaly_set: &std::collections::HashSet<usize>,
    rows: &[&::engine::intruder::IntruderHit],
    theme: &Th,
) -> impl IntoElement {
    div()
                .flex()
                .flex_col()
                .flex_1()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .children(if rows.is_empty() {
                    vec![div()
                        .p_4()
                        .text_xs()
                        .opacity(0.5)
                        .text_color(theme.text_muted)
                        .child(
                            "Define an injection point and payloads, then Attack. Outliers in status/length get flagged.",
                        )
                        .into_any_element()]
                } else {
                    rows.iter()
                        .map(|h| hit_row(h, anomaly_set.contains(&h.index), theme).into_any_element())
                        .collect()
                })
}

pub(super) fn hit_row(
    h: &::engine::intruder::IntruderHit,
    anom: bool,
    theme: &Th,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py_1p5()
        .border_b_1()
        .border_color(theme.border_subtle)
        .text_xs()
        .bg(if anom {
            rgb(0xeab308).opacity(0.08)
        } else {
            rgba(0x00000000)
        })
        .child(
            div()
                .w(px(28.0))
                .text_xs()
                .opacity(0.5)
                .text_color(theme.text_muted)
                .child(format!("{}", h.index)),
        )
        .child(
            div()
                .w(px(32.0))
                .font_weight(FontWeight::BOLD)
                .text_color(intruder_status_color(h.status))
                .child(if h.status == 0 {
                    "ERR".to_string()
                } else {
                    format!("{}", h.status)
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
                .child(div().truncate().child(h.payload.clone())),
        )
        .children(h.grep_match.then(|| {
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0x22c55e))
                .child("MATCH")
        }))
        .child(
            div()
                .w(px(64.0))
                .text_xs()
                .opacity(0.6)
                .text_color(theme.text_muted)
                .child(format!("{}b", h.length)),
        )
        .child(
            div()
                .w(px(44.0))
                .text_xs()
                .opacity(0.4)
                .text_color(theme.text_muted)
                .child(format!("{}ms", h.duration_ms)),
        )
        .into_any_element()
}
