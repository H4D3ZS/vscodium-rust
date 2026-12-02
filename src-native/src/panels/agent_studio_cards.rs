//! Small presentational helper for the Agent Studio panel.
use gpui_kit::gpui::*;

pub(crate) fn studio_stat_card(
    theme: &crate::theme::Theme,
    label: &str,
    value: &str,
) -> impl IntoElement {
    let label = label.to_string();
    let value = value.to_string();
    div()
        .flex()
        .flex_col()
        .gap_0p5()
        .px_2p5()
        .py_1p5()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .flex_grow(1.0)
        .child(div().text_xs().text_color(theme.text_muted).child(label))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .truncate()
                .text_color(theme.text_primary)
                .child(value),
        )
}
