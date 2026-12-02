use super::*;
use ::engine::domain::acp::harnesses::RUST_HARNESSES;

pub(super) fn toggle(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let theme = &state.theme;
    let open = state.terminal.harness_picker.is_some();
    super::toolbar::button(theme)
        .id("terminal-harness-toggle")
        .gap_1p5()
        .text_color(if open { theme.accent } else { theme.text_muted })
        .child(ui_icon(IconName::Sparkles, 12.0, theme.accent))
        .child("Agents")
        .child(icon_12(IconName::ChevronDown, theme.text_subtle))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.state.terminal.shell_picker_open = false;
                this.state.toggle_terminal_harnesses();
                cx.notify();
            }),
        )
}

pub(super) fn shelf(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> Option<AnyElement> {
    let installed = state.terminal.harness_picker.as_ref()?;
    let theme = &state.theme;
    Some(
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .px_3()
            .py_2()
            .bg(theme.bg_raised)
            .border_b_1()
            .border_color(theme.border_subtle)
            .children(
                RUST_HARNESSES
                    .iter()
                    .filter(|h| h.terminal_args.is_some())
                    .map(|harness| {
                        let available = installed.contains(&harness.id);
                        div()
                            .id(harness.id)
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded(px(5.0))
                            .border_1()
                            .border_color(theme.border_subtle)
                            .bg(theme.bg_editor)
                            .cursor_pointer()
                            .hover(|button| button.bg(theme.bg_hover))
                            .text_xs()
                            .text_color(theme.text_primary)
                            .child(ui_icon(
                                IconName::ChevronRight,
                                12.0,
                                if available {
                                    theme.accent
                                } else {
                                    theme.text_subtle
                                },
                            ))
                            .child(harness.name)
                            .children(
                                (!available)
                                    .then(|| div().text_color(theme.text_muted).child("Setup")),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    this.state.launch_terminal_harness(harness);
                                    cx.notify();
                                }),
                            )
                    }),
            )
            .into_any_element(),
    )
}

pub(super) fn status(state: &HadesNativeState) -> impl IntoElement {
    let theme = &state.theme;
    let pty = state.terminal.active_pty();
    let connected = pty.as_ref().is_some_and(|pty| pty.is_connected());
    let cwd = pty.as_ref().and_then(|pty| {
        let grid = pty.grid.lock().ok()?;
        let reported = grid.working_directory_uri().and_then(|uri| {
            let rest = uri.strip_prefix("file://")?;
            let path = &rest[rest.find('/')?..];
            let path = urlencoding::decode(path).ok()?;
            Some(std::path::PathBuf::from(path.as_ref()))
        });
        Some(reported.unwrap_or_else(|| pty.initial_directory.clone()))
    });
    let branch = cwd
        .as_ref()
        .filter(|cwd| state.workspace.is_open && cwd.starts_with(&state.workspace.root))
        .and((!state.scm.branch.is_empty()).then(|| state.scm.branch.clone()));
    let display_dir = cwd.unwrap_or_else(|| state.workspace_or_home());
    let shown_dir = dirs::home_dir()
        .and_then(|home| display_dir.strip_prefix(home).ok())
        .map_or_else(
            || display_dir.display().to_string(),
            |rest| {
                if rest.as_os_str().is_empty() {
                    "~".into()
                } else {
                    format!("~/{}", rest.display())
                }
            },
        );
    div()
        .flex()
        .items_center()
        .gap_2()
        .flex_shrink_0()
        .h(px(21.))
        .px_2()
        .border_t_1()
        .border_color(theme.border_subtle.opacity(0.55))
        .bg(theme.bg_editor)
        .text_xs()
        .text_color(theme.text_subtle)
        .child(ui_icon(IconName::Folder, 11., theme.text_subtle))
        .child(div().min_w_0().truncate().child(shown_dir))
        .children(branch.map(|branch| div().flex_shrink_0().child(format!("⎇ {branch}"))))
        .children(
            (pty.is_some() && !connected)
                .then(|| div().ml_auto().flex_shrink_0().child("Session ended")),
        )
}
