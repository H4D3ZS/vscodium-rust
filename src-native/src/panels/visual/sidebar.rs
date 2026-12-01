//! Panel registrations, command-palette commands and the status-bar action.

use super::{is_json_file, widgets::button};
use crate::app_state::HadesNativeState;
use crate::commands::{Command, CommandRegistry};
use crate::panels::traits::WorkbenchPanel;
use crate::ui::icons::IconName;
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::sync::Arc;

pub struct MermaidPanel;
pub struct JsonVisualPanel;

fn open_tabs(
    state: &HadesNativeState,
    prefix: &str,
    cx: &mut Context<HadesAppView>,
) -> Vec<AnyElement> {
    let theme = &state.theme;
    state
        .editor
        .tabs
        .iter()
        .enumerate()
        .filter(|(_, t)| t.path.starts_with(prefix))
        .map(|(i, t)| {
            div()
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .cursor_pointer()
                .text_xs()
                .text_color(theme.text_primary)
                .hover(|s| s.bg(theme.bg_hover))
                .child(t.title.clone())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
                        this.state.select_tab(i);
                        cx.notify();
                    }),
                )
                .into_any_element()
        })
        .collect()
}

fn panel(
    state: &HadesNativeState,
    hint: &str,
    action: AnyElement,
    list: Vec<AnyElement>,
) -> AnyElement {
    let theme = &state.theme;
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .size_full()
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(hint.to_string()),
        )
        .child(action)
        .children(list)
        .into_any_element()
}

impl WorkbenchPanel for MermaidPanel {
    fn id(&self) -> &'static str {
        "mermaid"
    }
    fn title(&self) -> &'static str {
        "DIAGRAMS"
    }
    fn icon(&self) -> IconName {
        IconName::LayoutTemplate
    }
    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        let go = button(&state.theme, "Diagrams in active file", false).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _e: &MouseDownEvent, _w, cx| {
                this.state.open_mermaid_from_active_tab();
                cx.notify();
            }),
        );
        let hint = "Open a .mmd file, or render the ```mermaid blocks of the active file.";
        panel(
            state,
            hint,
            go.into_any_element(),
            open_tabs(state, "visual://mermaid/", cx),
        )
    }
}

impl WorkbenchPanel for JsonVisualPanel {
    fn id(&self) -> &'static str {
        "json_visual"
    }
    fn title(&self) -> &'static str {
        "JSON VISUAL"
    }
    fn icon(&self) -> IconName {
        IconName::GitBranch
    }
    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        let go = button(&state.theme, "Visualize active JSON", false).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _e: &MouseDownEvent, _w, cx| {
                this.state.open_json_visual();
                cx.notify();
            }),
        );
        panel(
            state,
            "Tree and node-graph view of a .json file.",
            go.into_any_element(),
            open_tabs(state, "visual://json/", cx),
        )
    }
}

pub fn register_commands(registry: &mut CommandRegistry) {
    registry.register(Command {
        id: "visual.json.open",
        title: "Visual: Visualize JSON (tree and graph)",
        category: "Visual",
        shortcut: None,
        icon: IconName::GitBranch,
        handler: Arc::new(|view, _w, cx| {
            view.state.open_json_visual();
            cx.notify();
        }),
    });
    registry.register(Command {
        id: "visual.mermaid.fromFile",
        title: "Visual: Render Mermaid diagrams in this file",
        category: "Visual",
        shortcut: None,
        icon: IconName::LayoutTemplate,
        handler: Arc::new(|view, _w, cx| {
            view.state.open_mermaid_from_active_tab();
            cx.notify();
        }),
    });
}

/// "Visualize" chip for the status bar when the active tab is a JSON file.
pub fn status_action(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> Option<AnyElement> {
    state.active_tab().filter(|t| is_json_file(&t.path))?;
    let theme = &state.theme;
    Some(
        div()
            .cursor_pointer()
            .px_1p5()
            .py_0p5()
            .rounded(px(3.0))
            .text_color(theme.accent)
            .hover(|s| s.bg(theme.bg_hover))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _e: &MouseDownEvent, _w, cx| {
                    this.state.open_json_visual();
                    cx.notify();
                }),
            )
            .child("Visualize")
            .into_any_element(),
    )
}
