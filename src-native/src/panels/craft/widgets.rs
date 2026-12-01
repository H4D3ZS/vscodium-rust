//! Small shared widgets for the Craft panel.

use crate::state::TextFieldCapture;
use crate::theme::Theme;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub fn section(theme: &Theme, title: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .pb_2()
        .border_b_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text_muted)
                .child(title.to_string()),
        )
}

pub fn button(theme: &Theme, label: &str, icon: IconName, enabled: bool, accent: bool) -> Div {
    let fg = if enabled {
        theme.text_primary
    } else {
        theme.text_subtle
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1p5()
        .px_2p5()
        .py_1()
        .rounded(px(5.0))
        .text_xs()
        .bg(if enabled && accent {
            theme.accent
        } else {
            theme.bg_raised
        })
        .border_1()
        .border_color(theme.border_subtle)
        .text_color(fg)
        .cursor_pointer()
        .child(icon_12(icon, fg))
        .child(label.to_string())
}

pub fn chip(theme: &Theme, label: &str, selected: bool) -> Div {
    div()
        .px_2()
        .py_0p5()
        .rounded(px(10.0))
        .text_xs()
        .cursor_pointer()
        .border_1()
        .border_color(if selected {
            theme.accent
        } else {
            theme.border_subtle
        })
        .bg(if selected {
            theme.bg_active
        } else {
            theme.bg_raised
        })
        .text_color(if selected {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .child(label.to_string())
}

/// A text field that takes keystrokes while it owns `capture`.
pub fn field(
    theme: &Theme,
    active: bool,
    value: &str,
    placeholder: &str,
    capture: TextFieldCapture,
    cx: &mut Context<HadesAppView>,
) -> Div {
    let empty = value.is_empty();
    div()
        .px_2()
        .py_1()
        .rounded(px(4.0))
        .bg(theme.bg_input)
        .border_1()
        .border_color(if active {
            theme.border_focus
        } else {
            theme.border_subtle
        })
        .cursor_pointer()
        .text_xs()
        .text_color(if empty {
            theme.text_subtle
        } else {
            theme.text_primary
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| {
                this.state.text_capture = capture;
                cx.notify();
            }),
        )
        .child(if empty {
            placeholder.to_string()
        } else {
            value.to_string()
        })
}
