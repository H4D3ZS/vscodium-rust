// Context Menu System for Native GPUI.
//
// Provides a floating overlay context menu triggered by right-click events and titlebar menus.
// Supports menu items with labels, shortcuts, separators, disabled states, and full click execution.
// Used by Explorer (file operations), Tab strip (close actions), Terminal, and Titlebar Menus.

use crate::theme::Theme;
use crate::ui::icons::{icon_14, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

/// A single context menu item.
#[derive(Clone, Debug)]
pub enum ContextMenuItem {
    Action {
        label: String,
        shortcut: Option<String>,
        icon: Option<IconName>,
        disabled: bool,
        danger: bool,
    },
    Separator,
}

impl ContextMenuItem {
    pub fn action(label: &str) -> Self {
        Self::Action {
            label: label.to_string(),
            shortcut: None,
            icon: None,
            disabled: false,
            danger: false,
        }
    }

    pub fn with_shortcut(mut self, shortcut: &str) -> Self {
        if let Self::Action {
            shortcut: ref mut s,
            ..
        } = self
        {
            *s = Some(shortcut.to_string());
        }
        self
    }

    pub fn with_icon(mut self, icon: IconName) -> Self {
        if let Self::Action {
            icon: ref mut i, ..
        } = self
        {
            *i = Some(icon);
        }
        self
    }

    pub fn disabled(mut self) -> Self {
        if let Self::Action {
            disabled: ref mut d,
            ..
        } = self
        {
            *d = true;
        }
        self
    }

    pub fn danger(mut self) -> Self {
        if let Self::Action {
            danger: ref mut dg, ..
        } = self
        {
            *dg = true;
        }
        self
    }

    pub fn separator() -> Self {
        Self::Separator
    }
}

/// Context menu state managed in HadesNativeState.
#[derive(Clone, Debug, Default)]
pub struct ContextMenuState {
    pub is_open: bool,
    pub position_x: f32,
    pub position_y: f32,
    pub items: Vec<ContextMenuItem>,
    pub selected_idx: Option<usize>,
    /// Opaque context for the handler (e.g., file path for explorer menu).
    pub context: String,
}

impl ContextMenuState {
    pub fn open(&mut self, x: f32, y: f32, items: Vec<ContextMenuItem>, context: String) {
        self.is_open = true;
        self.position_x = x;
        self.position_y = y;
        self.items = items;
        self.selected_idx = None;
        self.context = context;
    }

    pub fn show(&mut self, x: f32, y: f32, items: Vec<ContextMenuItem>) {
        self.open(x, y, items, String::new());
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.items.clear();
        self.selected_idx = None;
        self.context.clear();
    }
}

/// Predefined context menus for common scenarios.
pub fn explorer_file_context_menu() -> Vec<ContextMenuItem> {
    vec![
        ContextMenuItem::action("Open").with_shortcut("Enter"),
        ContextMenuItem::action("Open to the Side").with_shortcut("Ctrl+Enter"),
        ContextMenuItem::separator(),
        ContextMenuItem::action("New File...").with_icon(IconName::Plus),
        ContextMenuItem::action("New Folder...").with_icon(IconName::FolderPlus),
        ContextMenuItem::separator(),
        ContextMenuItem::action("Cut").with_shortcut("Ctrl+X"),
        ContextMenuItem::action("Copy").with_shortcut("Ctrl+C"),
        ContextMenuItem::action("Copy Path").with_shortcut("Ctrl+Shift+C"),
        ContextMenuItem::action("Copy Relative Path"),
        ContextMenuItem::separator(),
        ContextMenuItem::action("Rename...").with_shortcut("F2"),
        ContextMenuItem::action("Delete")
            .with_shortcut("Delete")
            .danger(),
    ]
}

pub fn explorer_blank_context_menu() -> Vec<ContextMenuItem> {
    vec![
        ContextMenuItem::action("New File...").with_icon(IconName::Plus),
        ContextMenuItem::action("New Folder...").with_icon(IconName::FolderPlus),
        ContextMenuItem::separator(),
        ContextMenuItem::action("Reveal in File Explorer"),
        ContextMenuItem::action("Open in Integrated Terminal"),
        ContextMenuItem::separator(),
        ContextMenuItem::action("Refresh Explorer").with_icon(IconName::RefreshCw),
        ContextMenuItem::separator(),
        ContextMenuItem::action("Close Folder").with_shortcut("Ctrl+K F"),
    ]
}

pub fn tab_context_menu() -> Vec<ContextMenuItem> {
    tab_context_menu_for(false)
}

pub fn tab_context_menu_for(is_pinned: bool) -> Vec<ContextMenuItem> {
    vec![
        ContextMenuItem::action("Close").with_shortcut("Ctrl+W"),
        ContextMenuItem::action("Close Others"),
        ContextMenuItem::action("Close All"),
        ContextMenuItem::action("Close Folder").with_shortcut("Ctrl+K F"),
        ContextMenuItem::action("Close to the Right"),
        ContextMenuItem::separator(),
        ContextMenuItem::action("Copy Path").with_shortcut("Ctrl+Shift+C"),
        ContextMenuItem::action("Reveal in Explorer"),
        ContextMenuItem::separator(),
        if is_pinned {
            ContextMenuItem::action("Unpin Tab")
        } else {
            ContextMenuItem::action("Pin Tab")
        },
    ]
}

#[allow(dead_code)]
pub fn terminal_context_menu() -> Vec<ContextMenuItem> {
    vec![
        ContextMenuItem::action("Copy").with_shortcut("Ctrl+C"),
        ContextMenuItem::action("Paste").with_shortcut("Ctrl+V"),
        ContextMenuItem::separator(),
        ContextMenuItem::action("Select All").with_shortcut("Ctrl+A"),
        ContextMenuItem::action("Clear Terminal"),
        ContextMenuItem::separator(),
        ContextMenuItem::action("Split Terminal"),
        ContextMenuItem::action("Kill Terminal"),
    ]
}

/// Execute an action triggered from a context menu item.
pub fn execute_context_menu_action(
    view: &mut HadesAppView,
    label: &str,
    context: &str,
    window: &mut Window,
    cx: &mut Context<HadesAppView>,
) {
    match label {
        "New File" | "New File..." => {
            let parent = if !context.is_empty() {
                let p = std::path::Path::new(context);
                if p.is_dir() {
                    Some(p.to_path_buf())
                } else {
                    p.parent().map(|d| d.to_path_buf())
                }
            } else if view.state.workspace.is_open && view.state.workspace.root.is_dir() {
                Some(view.state.workspace.root.clone())
            } else {
                None
            };
            if let Some(ref p) = parent {
                crate::state::file_tree::FileNode::expand_path(&mut view.state.workspace.tree, p);
            }
            view.state.workspace.explorer_create = Some(crate::app_state::ExplorerCreateState {
                is_dir: false,
                name: String::new(),
                parent_dir: parent,
            });
            view.state.layout.focused = crate::app_state::FocusedPanel::Explorer;
            window.focus(&view.focus_handle, cx);
            cx.notify();
        }
        "Open File..." | "Open File" => {
            view.prompt_open_file(window, cx);
        }
        "Open Folder..." | "Open Folder" => {
            view.prompt_open_folder(window, cx);
        }
        "Save" => {
            view.save_current_file(window, cx);
        }
        "Save As..." | "Save As" => {
            view.prompt_save_file_as(window, cx);
        }
        "Save All" => {
            for tab in &mut view.state.editor.tabs {
                if tab.dirty {
                    let _ = std::fs::write(&tab.path, tab.content());
                    tab.dirty = false;
                }
            }
            view.state.toast_manager.push_info("All files saved");
            cx.notify();
        }
        "Exit" => {
            std::process::exit(0);
        }
        "Close Folder" | "Close Workspace" => {
            view.close_workspace(window, cx);
        }
        "Close" | "Close Tab" => {
            let target_idx = context.parse::<usize>().ok().or(view.state.editor.active_idx);
            if let Some(idx) = target_idx {
                view.close_tab(idx, window, cx);
            }
        }
        "Close Others" => {
            let target_idx = context.parse::<usize>().ok().or(view.state.editor.active_idx);
            if let Some(idx) = target_idx {
                if idx < view.state.editor.tabs.len() {
                    let target_path = view.state.editor.tabs[idx].path.clone();
                    view.state
                        .editor.tabs
                        .retain(|t| t.is_pinned || t.path == target_path);
                    view.state.editor.active_idx = view
                        .state
                        .editor.tabs
                        .iter()
                        .position(|t| t.path == target_path)
                        .or(Some(0));
                    view.state.save_session();
                }
            }
        }
        "Close to the Right" => {
            let target_idx = context.parse::<usize>().ok().or(view.state.editor.active_idx);
            if let Some(idx) = target_idx {
                let mut i = 0;
                view.state.editor.tabs.retain(|t| {
                    let keep = i <= idx || t.is_pinned;
                    i += 1;
                    keep
                });
                if let Some(active) = view.state.editor.active_idx {
                    if active >= view.state.editor.tabs.len() {
                        view.state.editor.active_idx = view.state.editor.tabs.len().checked_sub(1);
                    }
                }
                view.state.save_session();
            }
        }
        "Close All" | "Close All Tabs" => {
            view.state.editor.tabs.retain(|t| t.is_pinned);
            if view.state.editor.tabs.is_empty() {
                view.state.editor.active_idx = None;
                view.editor.update(cx, |ed, cx| {
                    ed.set_value("", window, cx);
                });
            } else {
                view.state.editor.active_idx = Some(0);
            }
            view.state.save_session();
        }
        "Reveal in Explorer" => {
            let target_idx = context.parse::<usize>().ok().or(view.state.editor.active_idx);
            if let Some(idx) = target_idx {
                let title = view.state.editor.tabs.get(idx).map(|t| t.title.clone());
                if let Some(t) = title {
                    view.state
                        .set_activity(crate::app_state::ActivityTab::Explorer);
                    view.state.layout.left_open = true;
                    view.state
                        .toast_manager
                        .push_info(&format!("Revealed: {t}"));
                }
            }
        }
        "Pin Tab" => {
            let target_idx = context.parse::<usize>().ok().or(view.state.editor.active_idx);
            if let Some(idx) = target_idx {
                view.state.pin_tab(idx);
                view.state.toast_manager.push_info("Tab pinned");
            }
        }
        "Unpin Tab" => {
            let target_idx = context.parse::<usize>().ok().or(view.state.editor.active_idx);
            if let Some(idx) = target_idx {
                view.state.unpin_tab(idx);
                view.state.toast_manager.push_info("Tab unpinned");
            }
        }
        "Copy" => {
            match view.state.selected_text() {
                Some(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                None => {
                    view.state
                        .toast_manager
                        .push_warning("Nothing selected to copy");
                }
            }
        }
        "Cut" => {
            match view.state.cut_selection() {
                Some(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    cx.notify();
                }
                None => {
                    view.state
                        .toast_manager
                        .push_warning("Nothing selected to cut");
                }
            }
        }
        "Select All" => {
            view.state.select_all();
        }
        "Start Debugging" => {
            crate::ui::quick_open::execute_command(
                view,
                "workbench.action.debug.selectAndStart",
                window,
                cx,
            );
        }
        "Run Task" => {
            crate::ui::quick_open::execute_command(view, "workbench.action.tasks.runTask", window, cx);
        }
        "Toggle Left Sidebar" => {
            view.state.toggle_left_sidebar();
        }
        "Toggle Bottom Terminal" | "Toggle Terminal" => {
            if !view.state.layout.bottom_open || view.state.layout.bottom_tab != crate::domain::layout::BottomPanelTab::Terminal {
                view.state.layout.bottom_open = true;
                view.state.set_bottom_tab(crate::domain::layout::BottomPanelTab::Terminal);
                view.state.layout.focused = crate::domain::layout::FocusedPanel::Terminal;
                view.state.ensure_pty();
            } else {
                view.state.layout.bottom_open = false;
            }
            cx.notify();
        }
        "Toggle Agent Studio" => {
            view.state.layout.right_open = !view.state.layout.right_open;
        }
        "Zoom In" => {
            view.state.settings.font_size = (view.state.settings.font_size + 1).min(36);
            view.state.toast_manager.push_info(&format!("Zoom In (Font: {}px)", view.state.settings.font_size));
        }
        "Zoom Out" => {
            view.state.settings.font_size = (view.state.settings.font_size.saturating_sub(1)).max(9);
            view.state.toast_manager.push_info(&format!("Zoom Out (Font: {}px)", view.state.settings.font_size));
        }
        "Reset Zoom" => {
            view.state.settings.font_size = 14;
            view.state.toast_manager.push_info("Reset Zoom (Font: 14px)");
        }
        "New Terminal" => {
            view.state.layout.bottom_open = true;
            view.state.set_bottom_tab(crate::domain::layout::BottomPanelTab::Terminal);
            view.state.layout.focused = crate::domain::layout::FocusedPanel::Terminal;
            view.state.spawn_terminal(None);
            cx.notify();
        }
        "Clear Terminal" => {
            view.state.terminal.clear();
        }
        "Split Terminal" => {
            view.state.layout.bottom_open = true;
            view.state.set_bottom_tab(crate::domain::layout::BottomPanelTab::Terminal);
            view.state.layout.focused = crate::domain::layout::FocusedPanel::Terminal;
            view.state.spawn_terminal(None);
            view.state.toast_manager.push_info("Spawned new split terminal session");
            cx.notify();
        }
        "Kill Terminal" => {
            view.state.terminal.kill_active();
        }
        "Open" => {
            if !context.is_empty() {
                view.open_file(context, window, cx);
            }
        }
        "Open to the Side" => {
            if !context.is_empty() {
                if !view.state.editor.is_split {
                    view.state.split_editor();
                }
                view.open_file(context, window, cx);
            }
        }
        "New Folder" | "New Folder..." => {
            let parent = if !context.is_empty() {
                let p = std::path::Path::new(context);
                if p.is_dir() {
                    Some(p.to_path_buf())
                } else {
                    p.parent().map(|d| d.to_path_buf())
                }
            } else if view.state.workspace.is_open && view.state.workspace.root.is_dir() {
                Some(view.state.workspace.root.clone())
            } else {
                None
            };
            if let Some(ref p) = parent {
                crate::state::file_tree::FileNode::expand_path(&mut view.state.workspace.tree, p);
            }
            view.state.workspace.explorer_create = Some(crate::app_state::ExplorerCreateState {
                is_dir: true,
                name: String::new(),
                parent_dir: parent,
            });
            view.state.layout.focused = crate::app_state::FocusedPanel::Explorer;
            window.focus(&view.focus_handle, cx);
            cx.notify();
        }
        "Copy Path" => {
            let path = if !context.is_empty() {
                context.to_string()
            } else if let Some(t) = view.state.active_tab() {
                t.path.clone()
            } else {
                String::new()
            };
            if path.is_empty() {
                view.state
                    .toast_manager
                    .push_warning("No path to copy");
            } else {
                cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                view.state
                    .toast_manager
                    .push_info(&format!("Copied: {}", path));
            }
        }
        "Copy Relative Path" => {
            let path_str = if !context.is_empty() {
                context
            } else if let Some(t) = view.state.active_tab() {
                &t.path
            } else {
                ""
            };
            if path_str.is_empty() {
                view.state
                    .toast_manager
                    .push_warning("No path to copy");
            } else {
                let rel = std::path::Path::new(path_str)
                    .strip_prefix(&view.state.workspace.root)
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|_| path_str.to_string());
                cx.write_to_clipboard(ClipboardItem::new_string(rel.clone()));
                view.state
                    .toast_manager
                    .push_info(&format!("Copied: {}", rel));
            }
        }
        "Delete" => {
            if !context.is_empty() {
                let p = std::path::Path::new(context);
                if p.exists() {
                    let res = if p.is_dir() {
                        std::fs::remove_dir_all(p)
                    } else {
                        std::fs::remove_file(p)
                    };
                    if res.is_ok() {
                        view.state.refresh_file_tree();
                        view.state.toast_manager.push_warning(&format!(
                            "Deleted {}",
                            p.file_name().unwrap_or_default().to_string_lossy()
                        ));
                    }
                }
            }
        }
        "Rename..." => {
            if !context.is_empty() {
                view.input_box
                    .open_rename(std::path::PathBuf::from(context));
                window.focus(&view.focus_handle, cx);
                cx.notify();
            }
        }
        "Refresh Explorer" | "Refresh" => {
            view.state.refresh_file_tree();
            cx.notify();
        }
        "Reveal in File Explorer" => {
            let target = if !context.is_empty() {
                std::path::PathBuf::from(context)
            } else {
                view.state.workspace.root.clone()
            };
            #[cfg(target_os = "windows")]
            {
                if target.is_dir() {
                    let _ = std::process::Command::new("explorer").arg(&target).spawn();
                } else if target.parent().is_some() {
                    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", target.display())).spawn();
                }
            }
            #[cfg(target_os = "macos")]
            {
                let _ = std::process::Command::new("open").arg("-R").arg(&target).spawn();
            }
            #[cfg(target_os = "linux")]
            {
                let parent = if target.is_dir() { target } else { target.parent().unwrap_or(std::path::Path::new("/")).to_path_buf() };
                let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
            }
        }
        "Open in Integrated Terminal" => {
            view.state.layout.bottom_open = true;
            view.state.layout.bottom_tab = crate::app_state::BottomPanelTab::Terminal;
            view.state.spawn_terminal(None);
            cx.notify();
        }
        _ => {
            view.state
                .toast_manager
                .push_info(&format!("Action: {}", label));
        }
    }
}

/// Render the floating context menu overlay with outside click dismissal and full action execution.
pub fn render_context_menu(
    state: &ContextMenuState,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> Option<impl IntoElement> {
    if !state.is_open || state.items.is_empty() {
        return None;
    }

    let x = state.position_x;
    let y = state.position_y;
    let context_val = state.context.clone();

    Some(
        div()
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, _window, cx| {
                    this.state.context_menu.close();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _event, _window, cx| {
                    this.state.context_menu.close();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .min_w(px(200.0))
                    .rounded(px(6.0))
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(theme.border_subtle)
                    .shadow_lg()
                    .py_1()
                    .children(state.items.iter().enumerate().map(|(idx, item)| {
                        match item {
                            ContextMenuItem::Separator => div()
                                .w_full()
                                .h(px(1.0))
                                .bg(theme.border_subtle)
                                .my_0p5()
                                .into_any_element(),
                            ContextMenuItem::Action {
                                label,
                                shortcut,
                                icon,
                                disabled,
                                danger,
                            } => {
                                let is_selected = state.selected_idx == Some(idx);
                                let text_color = if *danger {
                                    theme.status_red
                                } else if *disabled {
                                    theme.text_subtle
                                } else if is_selected {
                                    theme.text_primary
                                } else {
                                    theme.text_muted
                                };

                                let mut row = div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .px_3()
                                    .py_1()
                                    .text_xs()
                                    .text_color(text_color);

                                if !*disabled {
                                    let lbl = label.clone();
                                    let ctx_str = context_val.clone();
                                    row = row
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _event, window, cx| {
                                                this.state.context_menu.close();
                                                execute_context_menu_action(
                                                    this, &lbl, &ctx_str, window, cx,
                                                );
                                                cx.notify();
                                            }),
                                        );
                                }

                                let mut left = div().flex().flex_row().items_center().gap_2();

                                if let Some(icon_name) = icon {
                                    left = left.child(icon_14(*icon_name, text_color));
                                }

                                left = left.child(div().child(label.to_string()));

                                let mut full = row.child(left);

                                if let Some(sc) = shortcut {
                                    full = full.child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.text_subtle)
                                            .ml_4()
                                            .child(sc.to_string()),
                                    );
                                }

                                full.into_any_element()
                            }
                        }
                    })),
            ),
    )
}

