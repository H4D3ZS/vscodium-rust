//! BREAKPOINTS section with the condition / hit-count / logpoint editor.

use super::ui_views::{empty, section, short, text_field};
use crate::app_state::{HadesNativeState, TextFieldCapture};
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

fn tag(b: &super::state::Breakpoint) -> Option<String> {
    match (&b.log_message, &b.hit_condition, &b.condition) {
        (Some(l), _, _) => Some(format!("log: {l}")),
        (_, Some(h), _) => Some(format!("hit: {h}")),
        (_, _, Some(c)) => Some(format!("if {c}")),
        _ => None,
    }
}

pub fn breakpoints(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> Div {
    let theme = &state.theme;
    let mut body: Vec<AnyElement> = Vec::new();
    for b in &state.debug.breakpoints {
        let id = b.id;
        let dot = if b.enabled {
            theme.status_red
        } else {
            theme.text_subtle
        };
        body.push(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .text_xs()
                .px_1()
                .hover(|s| s.bg(theme.bg_hover))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _e, _w, cx| {
                                        this.state.debug.toggle_breakpoint_enabled(id);
                                        cx.notify();
                                    }),
                                )
                                .child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(dot)),
                        )
                        .child(div().text_color(theme.text_primary).child(format!(
                            "{}:{}",
                            short(&b.file),
                            b.line
                        )))
                        .children(tag(b).map(|t| div().text_color(theme.text_subtle).child(t))),
                )
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            div()
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _e, _w, cx| {
                                        this.state.debug.begin_condition_edit(id);
                                        this.state.text_capture = TextFieldCapture::DebugCondition;
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::CircleDot, theme.text_subtle)),
                        )
                        .child(
                            div()
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _e, _w, cx| {
                                        this.state.debug.remove_breakpoint(id);
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::X, theme.text_subtle)),
                        ),
                )
                .into_any_element(),
        );
        if state.debug.cond_edit == Some(id) {
            body.push(text_field(
                state,
                &state.debug.cond_input,
                "condition | hit: N | log: msg  (Enter)",
                TextFieldCapture::DebugCondition,
                cx,
            ));
        }
    }
    if body.is_empty() {
        body.push(empty(
            theme,
            "Click the editor gutter (or F9) to add a breakpoint",
        ));
    }
    section(
        theme,
        IconName::CircleDot,
        format!("BREAKPOINTS ({})", state.debug.breakpoints.len()),
        body,
    )
}
