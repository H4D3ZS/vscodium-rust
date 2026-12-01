//! Collapsible panel sections: watch, variables, call stack, threads.

use crate::app_state::{HadesNativeState, TextFieldCapture};
use crate::theme::Theme;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::prelude::FluentBuilder;
use gpui_kit::gpui::*;

/// Rows drawn per list; the lists are not virtualized.
const MAX_ROWS: usize = 400;

pub fn short(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub fn section(theme: &Theme, icon: IconName, title: String, body: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(4.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .p_2()
        .gap_1()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .child(icon_12(icon, theme.accent))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.accent)
                        .child(title),
                ),
        )
        .children(body)
}

pub fn empty(theme: &Theme, text: &'static str) -> AnyElement {
    div()
        .py_1()
        .px_1()
        .text_xs()
        .text_color(theme.text_subtle)
        .child(text)
        .into_any_element()
}

/// A single-line field that takes keyboard capture when clicked.
pub fn text_field(
    state: &HadesNativeState,
    value: &str,
    placeholder: &'static str,
    target: TextFieldCapture,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;
    let active = state.text_capture == target;
    div()
        .flex()
        .items_center()
        .h(px(22.0))
        .px_2()
        .rounded(px(3.0))
        .bg(theme.bg_input)
        .border_1()
        .border_color(if active {
            theme.border_focus
        } else {
            theme.border_subtle
        })
        .cursor_pointer()
        .text_xs()
        .font_family("Consolas")
        .text_color(if value.is_empty() {
            theme.text_subtle
        } else {
            theme.text_primary
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| {
                this.state.text_capture = target;
                cx.notify();
            }),
        )
        .child(if value.is_empty() {
            placeholder.to_string()
        } else {
            format!("{value}{}", if active { "▏" } else { "" })
        })
        .into_any_element()
}

pub fn watch(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> Div {
    let theme = &state.theme;
    let mut body: Vec<AnyElement> = state
        .debug
        .watch_expressions
        .iter()
        .enumerate()
        .map(|(idx, w)| {
            div()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .text_xs()
                .px_1()
                .hover(|s| s.bg(theme.bg_hover))
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            div()
                                .text_color(theme.text_primary)
                                .child(w.expression.clone()),
                        )
                        .child(div().text_color(theme.text_subtle).child("="))
                        .child(
                            div()
                                .font_family("Consolas")
                                .text_color(theme.accent)
                                .child(w.value.clone()),
                        ),
                )
                .child(
                    div()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _e, _w, cx| {
                                this.state.debug.remove_watch(idx);
                                cx.notify();
                            }),
                        )
                        .child(icon_12(IconName::X, theme.text_subtle)),
                )
                .into_any_element()
        })
        .collect();
    body.push(text_field(
        state,
        &state.debug.new_watch_input,
        "+ Add watch expression (Enter)",
        TextFieldCapture::DebugWatch,
        cx,
    ));
    section(
        theme,
        IconName::Eye,
        format!("WATCH ({})", state.debug.watch_expressions.len()),
        body,
    )
}

pub fn variables(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> Div {
    let theme = &state.theme;
    let rows: Vec<AnyElement> = state
        .debug
        .variables
        .iter()
        .enumerate()
        .take(MAX_ROWS)
        .map(|(idx, v)| {
            let chevron = (v.reference != 0).then(|| {
                icon_12(
                    if v.expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    },
                    theme.text_subtle,
                )
            });
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .text_xs()
                .pl(px(4.0 + 12.0 * v.depth as f32))
                .when(v.reference != 0, |d| {
                    d.cursor_pointer().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            this.state.debug_toggle_variable(idx);
                            cx.notify();
                        }),
                    )
                })
                .hover(|s| s.bg(theme.bg_hover))
                .child(div().w(px(12.0)).children(chevron))
                .child(div().text_color(theme.text_primary).child(v.name.clone()))
                .child(
                    div()
                        .font_family("Consolas")
                        .text_color(theme.accent)
                        .child(v.value.clone()),
                )
                .child(
                    div()
                        .text_color(theme.text_subtle)
                        .child(v.var_type.clone()),
                )
                .into_any_element()
        })
        .collect();
    let body = if rows.is_empty() {
        vec![empty(theme, "Not paused")]
    } else {
        rows
    };
    section(theme, IconName::ListTree, "VARIABLES".into(), body)
}

pub fn call_stack(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> Div {
    let theme = &state.theme;
    let rows: Vec<AnyElement> = state
        .debug
        .call_stack
        .iter()
        .enumerate()
        .map(|(idx, f)| {
            let selected = idx == state.debug.selected_frame;
            div()
                .flex()
                .flex_row()
                .justify_between()
                .text_xs()
                .px_1()
                .rounded(px(2.0))
                .cursor_pointer()
                .bg(if selected {
                    theme.active_line_bg
                } else {
                    rgba(0x00000000)
                })
                .hover(|s| s.bg(theme.bg_hover))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _e, _w, cx| {
                        this.state.debug_select_frame(idx);
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .overflow_hidden()
                        .child(f.name.clone()),
                )
                .child(div().text_color(theme.text_subtle).child(format!(
                    "{}:{}",
                    short(&f.file),
                    f.line
                )))
                .into_any_element()
        })
        .collect();
    let body = if rows.is_empty() {
        vec![empty(theme, "Not paused")]
    } else {
        rows
    };
    section(theme, IconName::Layers, "CALL STACK".into(), body)
}

pub fn threads(state: &HadesNativeState) -> Div {
    let theme = &state.theme;
    let rows: Vec<AnyElement> = state
        .debug
        .threads
        .iter()
        .map(|t| {
            div()
                .flex()
                .justify_between()
                .text_xs()
                .px_1()
                .child(
                    div()
                        .text_color(theme.text_primary)
                        .child(format!("{} ({})", t.name, t.id)),
                )
                .child(div().text_color(theme.text_subtle).child(t.status.clone()))
                .into_any_element()
        })
        .collect();
    let body = if rows.is_empty() {
        vec![empty(theme, "No threads")]
    } else {
        rows
    };
    section(
        theme,
        IconName::Cpu,
        format!("THREADS ({})", state.debug.threads.len()),
        body,
    )
}
