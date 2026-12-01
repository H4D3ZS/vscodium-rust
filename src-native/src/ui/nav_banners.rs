//! Small editor-area widgets for navigation and file watching: the disk
//! conflict banner (keep mine / take theirs / compare), the explorer move
//! confirmation, and the tab drag payload.

use crate::app_state::HadesNativeState;
use crate::state::{ConflictChoice, OpenTab};
use crate::theme::Theme;
use crate::ui::icons::IconName;
use crate::HadesAppView;
use gpui_kit::gpui::*;

/// Payload while a tab is being dragged to a new position.
#[derive(Clone)]
pub struct TabDrag {
    pub from: usize,
    pub title: String,
}

impl TabDrag {
    pub fn new(from: usize, title: &str) -> Self {
        Self {
            from,
            title: title.to_string(),
        }
    }

    pub fn ghost(&self, _pos: Point<Pixels>, _w: &mut Window, cx: &mut App) -> Entity<TabGhost> {
        let title = self.title.clone();
        cx.new(|_| TabGhost(title))
    }
}

/// Payload while an explorer entry (its path) is being dragged.
#[derive(Clone)]
pub struct FileDrag(pub String);

impl FileDrag {
    pub fn ghost(&self, _pos: Point<Pixels>, _w: &mut Window, cx: &mut App) -> Entity<TabGhost> {
        let name = std::path::Path::new(&self.0)
            .file_name()
            .map_or(self.0.clone(), |n| n.to_string_lossy().into_owned());
        cx.new(|_| TabGhost(name))
    }
}

/// The label that follows the cursor during a tab drag.
pub struct TabGhost(String);

impl Render for TabGhost {
    fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_1()
            .rounded(px(4.0))
            .bg(rgba(0x000000cc))
            .text_xs()
            .text_color(rgb(0xffffff))
            .child(self.0.clone())
    }
}

/// Icon and colour for a tab's file type.
pub fn tab_icon(tab: &OpenTab, theme: &Theme) -> (IconName, Rgba) {
    let t = &tab.title;
    if tab.is_settings || tab.path == "hades://settings" {
        (IconName::Settings, theme.accent)
    } else if tab.path.starts_with("canvas://") {
        (IconName::LayoutDashboard, theme.accent)
    } else if t.ends_with(".rs") {
        (IconName::FileCode, rgb(0xe57373))
    } else if t.ends_with(".ts") || t.ends_with(".tsx") || t.ends_with(".js") {
        (IconName::FileCode, rgb(0x64b5f6))
    } else if t.ends_with(".toml") || t.ends_with(".json") {
        (IconName::FileCode, rgb(0xffb74d))
    } else if t.ends_with(".md") {
        (IconName::FileText, rgb(0x81c784))
    } else {
        (IconName::File, theme.text_subtle)
    }
}

fn button(theme: &Theme, label: &'static str) -> Div {
    div()
        .px_2p5()
        .py_0p5()
        .rounded(px(3.0))
        .cursor_pointer()
        .bg(theme.bg_raised)
        .hover(|s| s.bg(theme.bg_hover))
        .text_xs()
        .text_color(theme.text_primary)
        .child(label)
}

fn bar(theme: &Theme, message: String) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .w_full()
        .px_3()
        .py_1p5()
        .bg(rgba(0xeab30818))
        .border_b_1()
        .border_color(rgba(0xeab30840))
        .child(
            div()
                .text_xs()
                .text_color(theme.text_primary)
                .child(message),
        )
}

/// Banners to show above the editor: a disk conflict on the active tab, and a
/// pending explorer move.
pub fn render(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> Vec<AnyElement> {
    let theme = &state.theme;
    let mut out = Vec::new();
    if let Some(tab) = state.active_tab().filter(|t| t.conflict) {
        let name = tab.title.clone();
        let buttons = div()
            .flex()
            .flex_row()
            .gap_2()
            .child(button(theme, "Keep mine").on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _e, _w, cx| {
                    this.state.resolve_conflict(ConflictChoice::KeepMine);
                    cx.notify();
                }),
            ))
            .child(button(theme, "Take theirs").on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _e, window, cx| {
                    this.state.resolve_conflict(ConflictChoice::TakeTheirs);
                    this.sync_editor_widget(window, cx);
                    cx.notify();
                }),
            ))
            .child(button(theme, "Compare").on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _e, _w, cx| {
                    this.compare_with_disk();
                    cx.notify();
                }),
            ));
        let msg = format!("{name} changed on disk, and you have unsaved edits.");
        out.push(bar(theme, msg).child(buttons).into_any_element());
    }
    if let Some((src, dest)) = &state.workspace.pending_move {
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let to = dest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let buttons = div()
            .flex()
            .flex_row()
            .gap_2()
            .child(button(theme, "Move").on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _e, _w, cx| {
                    this.state.confirm_move();
                    cx.notify();
                }),
            ))
            .child(button(theme, "Cancel").on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _e, _w, cx| {
                    this.state.cancel_move();
                    cx.notify();
                }),
            ));
        out.push(
            bar(theme, format!("Move \"{name}\" into \"{to}\"?"))
                .child(buttons)
                .into_any_element(),
        );
    }
    out
}
