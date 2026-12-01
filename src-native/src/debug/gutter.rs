//! Editor gutter cell: breakpoint dot, stopped-line arrow, click and right-click.

use crate::app_state::{ActivityTab, TextFieldCapture};
use crate::theme::Theme;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::sync::Arc;

/// `path` is shared per frame, so each visible line costs one refcount bump.
pub fn marker(
    theme: &Theme,
    has_bp: bool,
    stopped: bool,
    path: &Arc<str>,
    line: usize,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let (p_click, p_right) = (path.clone(), path.clone());
    let glyph = if stopped {
        icon_12(IconName::ChevronRight, theme.status_yellow).into_any_element()
    } else {
        let dot = div().w(px(8.0)).h(px(8.0)).rounded_full();
        if has_bp {
            dot.bg(theme.status_red)
        } else {
            dot.hover(|s| s.bg(theme.status_red.opacity(0.35)))
        }
        .into_any_element()
    };
    div()
        .w(px(12.0))
        .h(px(22.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| {
                let added = this.state.debug.toggle_breakpoint(&p_click, line);
                let verb = if added { "added at" } else { "removed from" };
                this.state
                    .toast_manager
                    .push_info(&format!("Breakpoint {verb} line {line}"));
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _e, _w, cx| {
                let d = &mut this.state.debug;
                if !d.has_breakpoint_at(&p_right, line) {
                    d.toggle_breakpoint(&p_right, line);
                }
                if let Some(id) = d.breakpoint_id_at(&p_right, line) {
                    d.begin_condition_edit(id);
                    this.state.text_capture = TextFieldCapture::DebugCondition;
                    this.state.set_activity(ActivityTab::Debug);
                    this.state.layout.left_open = true;
                }
                cx.notify();
            }),
        )
        .child(glyph)
        .into_any_element()
}
