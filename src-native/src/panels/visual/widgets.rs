//! Small shared building blocks for the visual panels.

use crate::theme::Theme;
use crate::HadesAppView;
use gpui_kit::gpui::*;

/// A toolbar click handler: `(app, tab key, cx)`.
pub type Action = fn(&mut HadesAppView, &str, &mut Context<HadesAppView>);

/// `.click(cx, key, f)`: run `f` for the tab `key` on left click, then re-render.
pub trait ClickExt {
    fn click(self, cx: &mut Context<HadesAppView>, key: &str, f: Action) -> Self;
}

impl ClickExt for Div {
    fn click(self, cx: &mut Context<HadesAppView>, key: &str, f: Action) -> Self {
        let key = key.to_string();
        self.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
                f(this, &key, cx);
                cx.notify();
            }),
        )
    }
}

/// A toolbar button; the caller attaches the click handler.
pub fn button(theme: &Theme, label: impl Into<SharedString>, active: bool) -> Div {
    div()
        .px_2()
        .py_0p5()
        .rounded(px(4.0))
        .text_xs()
        .cursor_pointer()
        .bg(if active {
            theme.bg_active
        } else {
            theme.bg_raised
        })
        .text_color(if active {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .border_1()
        .border_color(theme.border_subtle)
        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
        .child(label.into())
}

pub fn toolbar(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .bg(theme.bg_titlebar)
        .border_b_1()
        .border_color(theme.border_subtle)
}

pub fn banner(label: impl Into<SharedString>, color: Rgba) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py_1p5()
        .text_xs()
        .bg(color)
        .child(label.into())
}

/// `path/to/file.json` -> `file.json`.
pub fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}
