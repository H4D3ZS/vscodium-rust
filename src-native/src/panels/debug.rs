//! Run & Debug side panel. State and DAP wiring live in `crate::debug`.

use crate::app_state::HadesNativeState;
use crate::debug::ui_breakpoints::breakpoints;
use crate::debug::ui_toolbar::toolbar;
use crate::debug::ui_views::{call_stack, section, threads, variables, watch};
use crate::ui::icons::IconName;
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub use crate::debug::state::{
    Breakpoint, DebugSessionStatus, DebugState, DebugThread, DebugVariable, StackFrame, WatchExpression,
};

/// Newest output lines drawn in the panel.
const OUTPUT_TAIL: usize = 25;

fn output_section(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> Option<Div> {
    let theme = &state.theme;
    if state.debug.debug_output.is_empty() {
        return None;
    }
    let mut body: Vec<AnyElement> = state
        .debug
        .debug_output
        .tail(OUTPUT_TAIL)
        .into_iter()
        .map(|line| div().font_family("Consolas").text_xs().text_color(theme.text_muted).py_0p5().child(line).into_any_element())
        .collect();
    body.push(
        div()
            .cursor_pointer()
            .text_xs()
            .text_color(theme.text_subtle)
            .hover(|s| s.text_color(theme.text_primary))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _e, _w, cx| {
                    this.state.debug.debug_output.clear();
                    cx.notify();
                }),
            )
            .child("Clear")
            .into_any_element(),
    );
    Some(section(theme, IconName::Terminal, "DEBUG OUTPUT".into(), body))
}

pub fn render_debug_panel(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let theme = &state.theme;
    div()
        .id("debug_panel_scroll")
        .flex()
        .flex_col()
        .size_full()
        .overflow_y_scroll()
        .bg(theme.bg_sidebar)
        .child(
            div()
                .flex()
                .flex_col()
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(crate::panels::run_configs::render_run_configs_section(state, cx)),
        )
        .child(toolbar(state, cx))
        .child(
            div()
                .id("debug_views_container")
                .flex()
                .flex_col()
                .p_2()
                .gap_2()
                .child(watch(state, cx))
                .child(variables(state, cx))
                .child(call_stack(state, cx))
                .child(threads(state))
                .child(breakpoints(state, cx))
                .children(output_section(state, cx)),
        )
}

pub struct DebugPanel;

impl crate::panels::traits::WorkbenchPanel for DebugPanel {
    fn id(&self) -> &'static str {
        "debug"
    }

    fn title(&self) -> &'static str {
        "RUN & DEBUG"
    }

    fn icon(&self) -> IconName {
        IconName::Bug
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_debug_panel(state, cx).into_any_element()
    }
}
