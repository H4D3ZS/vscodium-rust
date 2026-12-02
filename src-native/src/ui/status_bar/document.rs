use crate::app_state::HadesNativeState;
use crate::theme::Theme;
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub(super) fn cursor(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let (row, col, selection) = state.active_tab().map_or((1, 1, String::new()), |tab| {
        let secondary = tab.model.cursors.secondary.len();
        let selection = if secondary > 0 {
            format!(" ({} carets)", secondary + 1)
        } else if !tab.model.cursors.primary.is_empty() {
            " (selected)".into()
        } else {
            String::new()
        };
        (tab.cursor_row + 1, tab.cursor_col + 1, selection)
    });
    item(
        &state.theme,
        format!("Ln {row}, Col {col}{selection}"),
        cx.listener(|this, _event, _window, cx| {
            let commands = this.commands.clone();
            this.quick_open.open_line(&this.state, &commands);
            cx.notify();
        }),
    )
}

pub(super) fn format(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let (style, tab_size) = state.active_tab().map_or(("Spaces", 4), |tab| {
        let style = if tab.model.insert_spaces() {
            "Spaces"
        } else {
            "Tabs"
        };
        (style, tab.model.tab_size)
    });
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap_2()
        .child(item(
            &state.theme,
            format!("{style}: {tab_size}"),
            cx.listener(|this, _event, _window, cx| {
                if let Some(tab) = this.state.active_tab_mut() {
                    tab.model.tab_size = if tab.model.tab_size == 4 { 2 } else { 4 };
                    let new_size = tab.model.tab_size;
                    this.state
                        .toast_manager
                        .push_info(&format!("Indentation width changed to {new_size}"));
                }
                cx.notify();
            }),
        ))
        .child(item(
            &state.theme,
            "UTF-8",
            cx.listener(|this, _event, _window, cx| {
                this.state
                    .toast_manager
                    .push_info("File encoding: UTF-8 (Western/Unicode)");
                cx.notify();
            }),
        ))
        .child(item(
            &state.theme,
            active_line_ending(state),
            cx.listener(|this, _event, _window, cx| {
                let eol = active_line_ending(&this.state);
                this.state
                    .toast_manager
                    .push_info(&format!("End of Line Sequence: {eol}"));
                cx.notify();
            }),
        ))
}

pub(super) fn language(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let language =
        state
            .active_tab()
            .map_or("Plain Text", |tab| match tab.model.language.as_str() {
                "rust" => "Rust",
                "typescript" => "TypeScript",
                "javascript" => "JavaScript",
                "python" => "Python",
                "json" => "JSON",
                "toml" => "TOML",
                "markdown" => "Markdown",
                "bash" => "Shell Script",
                "html" => "HTML",
                "css" => "CSS",
                other => other,
            });
    item(
        &state.theme,
        language.to_owned(),
        cx.listener(|this, _event, _window, cx| {
            let commands = this.commands.clone();
            this.quick_open.open_commands(&this.state, &commands);
            cx.notify();
        }),
    )
}

fn item(
    theme: &Theme,
    label: impl Into<SharedString>,
    handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let label: SharedString = label.into();
    div()
        .flex_shrink_0()
        .max_w(px(180.0))
        .truncate()
        .cursor_pointer()
        .px_1p5()
        .py_0p5()
        .rounded(px(3.0))
        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
        .on_mouse_down(MouseButton::Left, handler)
        .child(label)
}

fn active_line_ending(state: &HadesNativeState) -> &'static str {
    if state
        .active_tab()
        .is_some_and(|tab| tab.lines.iter().any(|line| line.ends_with('\r')))
    {
        "CRLF"
    } else {
        "LF"
    }
}
