use super::*;

pub(super) fn render(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let theme = &state.theme;
    let blocks = state.terminal.warp_mode;
    let controls = div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .gap_1()
        .child(launcher::toggle(state, cx))
        .child(
            button(theme)
                .id("terminal-shell-picker")
                .gap_1()
                .children(state.terminal.preferred_shell.is_empty().then_some("Shell"))
                .children(
                    (!state.terminal.preferred_shell.is_empty())
                        .then(|| state.terminal.preferred_shell.clone()),
                )
                .child(icon_12(IconName::ChevronDown, theme.text_subtle))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, _, cx| {
                        app.state.terminal.shell_picker_open =
                            !app.state.terminal.shell_picker_open;
                        app.state.terminal.harness_picker = None;
                        cx.notify();
                    }),
                ),
        )
        .child(
            button(theme)
                .id("terminal-mode")
                .child(if blocks { "Blocks" } else { "Stream" })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, _, cx| {
                        app.state.terminal.warp_mode = !app.state.terminal.warp_mode;
                        cx.notify();
                    }),
                ),
        )
        .child(
            button(theme)
                .id("terminal-clear")
                .child(icon_12(IconName::Trash, theme.text_muted))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, _, cx| {
                        if app.state.terminal.warp_mode {
                            app.state.terminal.clear_blocks();
                            app.state.terminal.filter_query.clear();
                        }
                        app.state.terminal.clear();
                        cx.notify();
                    }),
                ),
        );

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .flex_shrink_0()
        .h(px(30.))
        .px_2()
        .bg(theme.bg_editor)
        .border_b_1()
        .border_color(theme.border_subtle.opacity(0.65))
        .child(tab_list(state, cx))
        .children(blocks.then(|| filter(state, cx)))
        .child(controls)
}

fn tab_list(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let theme = &state.theme;
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap_1()
        .child(
            div()
                .id("terminal-sessions")
                .flex()
                .min_w_0()
                .overflow_x_scroll()
                .flex_nowrap()
                .children(
                    state
                        .terminal
                        .sessions
                        .iter()
                        .enumerate()
                        .map(|(idx, session)| {
                            let selected = idx == state.terminal.active_idx;
                            div()
                                .id(("terminal-session", idx))
                                .flex()
                                .items_center()
                                .flex_shrink_0()
                                .gap_1p5()
                                .px_2()
                                .h(px(27.))
                                .text_xs()
                                .border_b_1()
                                .border_color(if selected {
                                    theme.accent
                                } else {
                                    theme.bg_editor
                                })
                                .bg(if selected {
                                    theme.bg_raised.opacity(0.7)
                                } else {
                                    theme.bg_editor
                                })
                                .text_color(if selected {
                                    theme.text_primary
                                } else {
                                    theme.text_muted
                                })
                                .cursor_pointer()
                                .hover(|tab| tab.bg(theme.bg_hover))
                                .child(session.title.clone())
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |app, _, _, cx| {
                                        app.state.terminal.select(idx);
                                        cx.notify();
                                    }),
                                )
                                .on_mouse_down(
                                    MouseButton::Middle,
                                    cx.listener(move |app, _, _, cx| {
                                        app.state.terminal.kill_idx(idx);
                                        cx.notify();
                                    }),
                                )
                                .child(
                                    button(theme)
                                        .id(("terminal-close", idx))
                                        .px_0p5()
                                        .child(ui_icon(IconName::X, 10., theme.text_subtle))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |app, _, _, cx| {
                                                cx.stop_propagation();
                                                app.state.terminal.kill_idx(idx);
                                                cx.notify();
                                            }),
                                        ),
                                )
                        }),
                ),
        )
        .child(
            button(theme)
                .id("terminal-new")
                .flex_shrink_0()
                .child(icon_12(IconName::Plus, theme.text_muted))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, _, cx| {
                        app.state.spawn_terminal(None);
                        cx.notify();
                    }),
                ),
        )
}

pub(super) fn shell_choices(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> Option<AnyElement> {
    if !state.terminal.shell_picker_open {
        return None;
    }
    let theme = &state.theme;
    let shells: &[&str] = if cfg!(windows) {
        &["powershell", "cmd", "bash", "wsl"]
    } else {
        &["zsh", "bash", "fish", "sh"]
    };
    Some(
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .bg(theme.bg_raised)
            .border_b_1()
            .border_color(theme.border_subtle)
            .child(
                div()
                    .px_1()
                    .text_xs()
                    .text_color(theme.text_subtle)
                    .child("New sessions"),
            )
            .children(shells.iter().map(|&shell| {
                let selected = state.terminal.preferred_shell == shell;
                button(theme)
                    .id(shell)
                    .text_color(if selected {
                        theme.accent
                    } else {
                        theme.text_muted
                    })
                    .child(shell)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |app, _, _, cx| {
                            app.state.terminal.preferred_shell = shell.to_string();
                            app.state.terminal.shell_picker_open = false;
                            cx.notify();
                        }),
                    )
            }))
            .into_any_element(),
    )
}

fn filter(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let theme = &state.theme;
    let query = &state.terminal.filter_query;
    let label = if query.is_empty() {
        "Filter blocks".into()
    } else {
        format!("{} · {}", query, state.terminal.filter_blocks().len())
    };
    div()
        .id("terminal-block-filter")
        .flex()
        .items_center()
        .gap_1()
        .text_xs()
        .text_color(theme.text_muted)
        .child(
            button(theme)
                .id("terminal-edit-filter")
                .gap_1()
                .child(ui_icon(IconName::Search, 11., theme.text_muted))
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, window, cx| {
                        app.focus_terminal(window, cx);
                        app.state.text_capture = crate::app_state::TextFieldCapture::TerminalFilter;
                        cx.stop_propagation();
                        cx.notify();
                    }),
                ),
        )
        .children((!query.is_empty()).then(|| {
            button(theme)
                .id("terminal-clear-filter")
                .child(icon_12(IconName::X, theme.text_subtle))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, _, cx| {
                        app.state.terminal.filter_query.clear();
                        cx.notify();
                    }),
                )
        }))
}

pub(super) fn button(theme: &crate::theme::Theme) -> Div {
    div()
        .flex()
        .items_center()
        .h(px(22.))
        .px_1p5()
        .rounded(px(4.))
        .text_xs()
        .text_color(theme.text_muted)
        .cursor_pointer()
        .hover(|button| button.bg(theme.bg_hover).text_color(theme.text_primary))
}
