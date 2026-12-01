//! Sidebar entry and command-palette command for the RE panel.

use super::{view::button, PREFIX};
use crate::app_state::HadesNativeState;
use crate::commands::{Command, CommandRegistry};
use crate::panels::traits::WorkbenchPanel;
use crate::ui::icons::IconName;
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::sync::Arc;

pub struct RePanel;

/// Ask for a file and open it; the dialog is the user's approval of that file.
fn pick_and_open(view: &mut HadesAppView) {
    if let Some(path) = rfd::FileDialog::new()
        .set_title("Analyze file (static, never executed)")
        .pick_file()
    {
        view.state.open_re_file(&path);
    }
}

impl WorkbenchPanel for RePanel {
    fn id(&self) -> &'static str {
        "reverse_engineering"
    }
    fn title(&self) -> &'static str {
        "REVERSE ENGINEERING"
    }
    fn icon(&self) -> IconName {
        IconName::Cpu
    }
    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        let theme = &state.theme;
        let open = button(theme, "Open file\u{2026}", false).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _e: &MouseDownEvent, _w, cx| {
                pick_and_open(this);
                cx.notify();
            }),
        );
        let tabs: Vec<AnyElement> = state
            .editor
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.path.starts_with(PREFIX))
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
            .collect();
        let hint = "Static analysis of PE/ELF/Mach-O, .NET, .asar, .apk and firmware. Opening a file approves it \
                    for the agent's re_* tools. Decompiling needs your own Ghidra or IDA.";
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .size_full()
            .child(div().text_xs().text_color(theme.text_muted).child(hint))
            .child(open)
            .children(tabs)
            .into_any_element()
    }
}

pub fn register_commands(registry: &mut CommandRegistry) {
    registry.register(Command {
        id: "re.open",
        title: "Reverse Engineering: Analyze a file\u{2026}",
        category: "Reverse Engineering",
        shortcut: None,
        icon: IconName::Cpu,
        handler: Arc::new(|view, _w, cx| {
            pick_and_open(view);
            cx.notify();
        }),
    });
}
