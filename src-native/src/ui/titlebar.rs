use crate::app_state::HadesNativeState;
use crate::ui::icons::{get_app_icon, icon_12, icon_14, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

mod chrome;

pub fn render_titlebar(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let window_width = state.layout.last_window_w;
    use crate::ui::responsive::SizeClass;
    let size_class = SizeClass::from_width(window_width);
    let compact = size_class != SizeClass::Expanded;
    let search_hint = window_width >= 1440.0;
    let workspace_label = state
        .workspace
        .root
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "No folder opened".to_string());

    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .flex_shrink_0()
        .h(px(36.0))
        .w_full()
        .bg(theme.bg_titlebar)
        .border_b_1()
        .border_color(theme.border_subtle)
        // macOS draws native window buttons over the transparent titlebar.
        .pl(px(if cfg!(target_os = "macos") {
            80.0
        } else {
            12.0
        }))
        .pr_3()
        .text_xs()
        .text_color(theme.text_muted)
        // Left: Vscodium Icon & Standard IDE Menu Items
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .min_w_0()
                .max_w(relative(if compact { 0.32 } else { 0.42 }))
                // App Logo Icon
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .w(px(20.0))
                        .h(px(20.0))
                        .child(img(get_app_icon()).w(px(18.0)).h(px(18.0))),
                )
                // Menus
                .child(
                    div()
                        .id("titlebar-menus")
                        .min_w_0()
                        .overflow_x_scroll()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_0p5()
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                                        let x: f32 = event.position.x.into();
                                        let y: f32 = (event.position.y + px(18.0)).into();
                                        this.state.context_menu.show(
                                            x,
                                            y,
                                            vec![
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "New File",
                                                )
                                                .with_shortcut("Ctrl+N"),
                                                crate::ui::context_menu::ContextMenuItem::separator(
                                                ),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Open File...",
                                                )
                                                .with_shortcut("Ctrl+O"),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Open Folder...",
                                                )
                                                .with_shortcut("Ctrl+K Ctrl+O"),
                                                crate::ui::context_menu::ContextMenuItem::separator(
                                                ),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Save",
                                                )
                                                .with_shortcut("Ctrl+S"),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Save As...",
                                                )
                                                .with_shortcut("Ctrl+Shift+S"),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Save All",
                                                )
                                                .with_shortcut("Ctrl+K S"),
                                                crate::ui::context_menu::ContextMenuItem::separator(
                                                ),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Close Tab",
                                                )
                                                .with_shortcut("Ctrl+W"),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Close All Tabs",
                                                ),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Close Folder",
                                                )
                                                .with_shortcut("Ctrl+K F"),
                                                crate::ui::context_menu::ContextMenuItem::separator(
                                                ),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Exit",
                                                )
                                                .with_shortcut("Alt+F4"),
                                            ],
                                        );
                                        cx.notify();
                                    }),
                                )
                                .child("File"),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, window, cx| {
                                        if this.state.find.open {
                                            this.close_editor_find(window, cx);
                                        } else {
                                            this.open_editor_find(window, cx);
                                        }
                                    }),
                                )
                                .child("Edit"),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                                        let x: f32 = event.position.x.into();
                                        let y: f32 = (event.position.y + px(18.0)).into();
                                        this.state.context_menu.show(
                                            x,
                                            y,
                                            vec![
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Copy",
                                                )
                                                .with_shortcut("Ctrl+C"),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Cut",
                                                )
                                                .with_shortcut("Ctrl+X"),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Paste",
                                                )
                                                .with_shortcut(if cfg!(target_os = "macos") {
                                                    "⌘V"
                                                } else {
                                                    "Ctrl+V"
                                                }),
                                                crate::ui::context_menu::ContextMenuItem::separator(
                                                ),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Select All",
                                                )
                                                .with_shortcut("Ctrl+A"),
                                            ],
                                        );
                                        cx.notify();
                                    }),
                                )
                                .child("Selection"),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                                        let x: f32 = event.position.x.into();
                                        let y: f32 = (event.position.y + px(18.0)).into();
                                        this.state.context_menu.show(
                                            x,
                                            y,
                                            vec![
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Toggle Left Sidebar",
                                                )
                                                .with_shortcut("Ctrl+B"),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Toggle Bottom Terminal",
                                                )
                                                .with_shortcut("Ctrl+J"),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Toggle Agent Studio",
                                                )
                                                .with_shortcut("Ctrl+L"),
                                                crate::ui::context_menu::ContextMenuItem::separator(
                                                ),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Zoom In",
                                                )
                                                .with_shortcut("Ctrl+="),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Zoom Out",
                                                )
                                                .with_shortcut("Ctrl+-"),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Reset Zoom",
                                                )
                                                .with_shortcut("Ctrl+0"),
                                            ],
                                        );
                                        cx.notify();
                                    }),
                                )
                                .child("View"),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.quick_open.open(&this.state, &this.commands);
                                        cx.notify();
                                    }),
                                )
                                .child("Go"),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                                        let x: f32 = event.position.x.into();
                                        let y: f32 = (event.position.y + px(18.0)).into();
                                        this.state.context_menu.show(
                                            x,
                                            y,
                                            vec![
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Start Debugging",
                                                )
                                                .with_shortcut("F5"),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Run Task",
                                                )
                                                .with_shortcut("Ctrl+Shift+B"),
                                                crate::ui::context_menu::ContextMenuItem::separator(
                                                ),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Clear Terminal",
                                                ),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Kill Terminal",
                                                ),
                                            ],
                                        );
                                        cx.notify();
                                    }),
                                )
                                .child("Run"),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                                        let x: f32 = event.position.x.into();
                                        let y: f32 = (event.position.y + px(18.0)).into();
                                        this.state.context_menu.show(
                                            x,
                                            y,
                                            vec![
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "New Terminal",
                                                )
                                                .with_shortcut("Ctrl+Shift+`"),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Split Terminal",
                                                )
                                                .with_shortcut("Ctrl+Shift+5"),
                                                crate::ui::context_menu::ContextMenuItem::separator(
                                                ),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Toggle Bottom Terminal",
                                                )
                                                .with_shortcut("Ctrl+J"),
                                                crate::ui::context_menu::ContextMenuItem::separator(
                                                ),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Clear Terminal",
                                                ),
                                                crate::ui::context_menu::ContextMenuItem::action(
                                                    "Kill Terminal",
                                                ),
                                            ],
                                        );
                                        cx.notify();
                                    }),
                                )
                                .child("Terminal"),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.quick_open.open_commands(&this.state, &this.commands);
                                        cx.notify();
                                    }),
                                )
                                .child("Help"),
                        ),
                ),
        )
        .child(chrome::drag_space(cx))
        .child(chrome::quick_open_button(
            workspace_label,
            search_hint,
            size_class == SizeClass::Compact,
            theme,
            cx,
        ))
        .child(chrome::drag_space(cx))
        // Right: Utility Icons, Layout Toggles, Chat Pill & Window Controls
        .child(
            div()
                .flex()
                .flex_row()
                .flex_shrink_0()
                .items_center()
                .gap_2()
                // Settings / Manage Gear Icon (exact TypeScript TitleBar parity)
                .child(
                    div()
                        .p_1()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.state
                                    .set_activity(crate::app_state::ActivityTab::Settings);
                                this.state.layout.left_open = true;
                                cx.notify();
                            }),
                        )
                        .child(icon_14(IconName::Settings, theme.text_muted)),
                )
                // Globe icon
                .child(
                    div()
                        .p_1()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.state
                                    .set_activity(crate::app_state::ActivityTab::ExternalBrowser);
                                this.state.layout.left_open = true;
                                cx.notify();
                            }),
                        )
                        .child(icon_14(IconName::Globe, theme.text_muted)),
                )
                // Panel Layout Toggles
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        // Toggle Left Sidebar
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(if state.layout.left_open {
                                    theme.bg_hover
                                } else {
                                    theme.bg_titlebar
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.state.layout.left_open = !this.state.layout.left_open;
                                        cx.notify();
                                    }),
                                )
                                .child(icon_14(
                                    IconName::PanelLeft,
                                    if state.layout.left_open {
                                        theme.text_primary
                                    } else {
                                        theme.text_subtle
                                    },
                                )),
                        )
                        // Toggle Bottom Panel
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(if state.layout.bottom_open {
                                    theme.bg_hover
                                } else {
                                    theme.bg_titlebar
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.state.toggle_bottom_panel();
                                        cx.notify();
                                    }),
                                )
                                .child(icon_14(
                                    IconName::PanelBottom,
                                    if state.layout.bottom_open {
                                        theme.text_primary
                                    } else {
                                        theme.text_subtle
                                    },
                                )),
                        )
                        // Toggle Right AI Sidebar (Col 1)
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(if state.layout.right_open {
                                    theme.bg_hover
                                } else {
                                    theme.bg_titlebar
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.state.layout.right_open =
                                            !this.state.layout.right_open;
                                        cx.notify();
                                    }),
                                )
                                .child(icon_14(
                                    IconName::PanelRight,
                                    if state.layout.right_open {
                                        theme.text_primary
                                    } else {
                                        theme.text_subtle
                                    },
                                )),
                        )
                        // Toggle iPhone Live Preview (Col 2)
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(if state.layout.iphone_open {
                                    theme.bg_hover
                                } else {
                                    theme.bg_titlebar
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.state.layout.iphone_open =
                                            !this.state.layout.iphone_open;
                                        cx.notify();
                                    }),
                                )
                                .child(icon_14(
                                    IconName::Smartphone,
                                    if state.layout.iphone_open {
                                        theme.accent
                                    } else {
                                        theme.text_subtle
                                    },
                                )),
                        )
                        // Toggle Both Side-by-Side (Dual View)
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .bg(if state.layout.right_open && state.layout.iphone_open {
                                    theme.bg_hover
                                } else {
                                    theme.bg_titlebar
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, _window, cx| {
                                        this.state.toggle_dual_sidebar();
                                        cx.notify();
                                    }),
                                )
                                .child(icon_14(
                                    IconName::Columns2,
                                    if state.layout.right_open && state.layout.iphone_open {
                                        theme.accent
                                    } else {
                                        theme.text_subtle
                                    },
                                )),
                        ),
                )
                // Security / APEX Shield Icon
                .child(
                    div()
                        .p_1()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.state
                                    .set_activity(crate::app_state::ActivityTab::ApexSecurity);
                                this.state.layout.left_open = true;
                                cx.notify();
                            }),
                        )
                        .child(icon_14(IconName::Shield, theme.text_muted)),
                )
                // Chat Pill with "+"
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .px_2p5()
                        .py_0p5()
                        .rounded(px(5.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.pill_border)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.pill_hover_bg).border_color(theme.ring_focus))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.state.layout.right_open = true;
                                this.state.create_agent_thread();
                                cx.notify();
                            }),
                        )
                        .child(icon_12(IconName::Bot, theme.accent))
                        .children((!compact).then(|| {
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child("AI Agent")
                        }))
                        .child(icon_12(IconName::Plus, theme.text_muted)),
                )
                .children((!cfg!(target_os = "macos")).then(|| chrome::window_controls(theme, cx))),
        )
}
