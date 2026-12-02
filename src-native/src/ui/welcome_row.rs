//! The welcome screen's action-row helper, split out of `welcome.rs` to keep
//! that file under the size ceiling. One responsive row: an icon, a
//! title/description that truncates when space is tight, and a fixed badge.

use crate::ui::components::drop_shadow;
use crate::ui::icons::{ui_icon, IconName};
use gpui_kit::gpui::*;

pub(super) fn render_welcome_action_row(
    icon: IconName,
    icon_color: impl Into<Rgba>,
    title: &str,
    desc: &str,
    badge: &str,
    theme: &crate::theme::Theme,
    handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let title_owned = title.to_string();
    let desc_owned = desc.to_string();
    let badge_owned = badge.to_string();

    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px_3()
        .py_2()
        .rounded(px(6.0))
        .bg(theme.bg_glass_card)
        .border_1()
        .border_color(theme.border_glass)
        .shadow(drop_shadow(theme.shadow_soft))
        .cursor_pointer()
        .hover(|s| s.bg(theme.bg_hover).border_color(theme.ring_focus))
        .on_mouse_down(MouseButton::Left, handler)
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap_2p5()
                .child(ui_icon(icon, 16.0, icon_color.into()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .truncate()
                                .child(title_owned),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .truncate()
                                .child(desc_owned),
                        ),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .ml_2()
                .px_1p5()
                .py_0p5()
                .rounded(px(3.0))
                .bg(theme.bg_app)
                .border_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .text_color(theme.text_subtle)
                .child(badge_owned),
        )
}
