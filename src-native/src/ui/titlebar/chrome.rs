use crate::theme::Theme;
use crate::ui::icons::{icon_12, ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub(super) fn drag_space(cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
        .flex_1()
        .min_w(px(6.0))
        .h_full()
        .cursor_move()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                if event.click_count == 2 {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            }),
        )
}

pub(super) fn quick_open_button(
    workspace_label: String,
    search_hint: bool,
    compact: bool,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .flex_1()
        .flex_basis(px(340.0))
        .min_w(px(80.0))
        .max_w(px(440.0))
        .h(px(26.0))
        .gap_2()
        .px_3()
        .bg(theme.pill_bg)
        .border_1()
        .border_color(theme.pill_border)
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(|s| s.border_color(theme.ring_focus).bg(theme.pill_hover_bg))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _event, _window, cx| {
                this.quick_open.open(&this.state, &this.commands);
                cx.notify();
            }),
        )
        .child(
            div()
                .flex_shrink_0()
                .child(ui_icon(IconName::Search, 12.0, theme.text_muted)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .min_w_0()
                        .truncate()
                        .child(workspace_label),
                )
                .children(search_hint.then(|| {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("Search files, symbols, commands")
                })),
        )
        .children((!compact).then(|| {
            div()
                .px_1p5()
                .py_0p5()
                .rounded(px(3.0))
                .bg(rgba(0xffffff14))
                .text_xs()
                .text_color(theme.text_muted)
                .flex_shrink_0()
                .child("Ctrl+P")
        }))
}

pub(super) fn window_controls(theme: &Theme, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .ml_1()
        .child(window_control(
            IconName::Minus,
            theme.text_muted,
            theme.bg_hover,
            cx.listener(|_this, _event, window, _cx| window.minimize_window()),
        ))
        .child(window_control(
            IconName::Square,
            theme.text_muted,
            theme.bg_hover,
            cx.listener(|_this, _event, window, _cx| window.zoom_window()),
        ))
        .child(window_control(
            IconName::X,
            theme.text_muted,
            rgb(0xe81123),
            cx.listener(|_this, _event, _window, cx| cx.quit()),
        ))
}

fn window_control(
    icon: IconName,
    foreground: Rgba,
    hover: Rgba,
    handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(28.0))
        .h(px(26.0))
        .rounded(px(3.0))
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .on_mouse_down(MouseButton::Left, handler)
        .child(icon_12(icon, foreground))
}
