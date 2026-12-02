use crate::{app_state::HadesNativeState, theme::Theme, HadesAppView};
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
    Selectable, Sizable,
};
use gpui_kit::*;

pub(crate) struct FindInputs {
    query: Entity<InputState>,
    replacement: Entity<InputState>,
}

impl FindInputs {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<HadesAppView>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Find in document"));
        let replacement = cx.new(|cx| InputState::new(window, cx).placeholder("Replace with"));
        cx.subscribe(&query, |app, input, event: &InputEvent, cx| {
            match event {
                InputEvent::Change => {
                    app.state.find.query = input.read(cx).value().to_string();
                    app.state.update_find_matches();
                }
                InputEvent::PressEnter { shift: true, .. } => app.state.find_prev(),
                InputEvent::PressEnter { .. } => app.state.find_next(),
                _ => return,
            }
            cx.notify();
        })
        .detach();
        cx.subscribe(&replacement, |app, input, event: &InputEvent, cx| {
            match event {
                InputEvent::Change => app.state.find.replace = input.read(cx).value().to_string(),
                InputEvent::PressEnter { .. } => app.state.replace_next(),
                _ => return,
            }
            cx.notify();
        })
        .detach();
        Self { query, replacement }
    }

    fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.query.focus_handle(cx).is_focused(window)
            || self.replacement.focus_handle(cx).is_focused(window)
    }
}

impl HadesAppView {
    pub(crate) fn open_editor_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.diff_viewer.is_open || !self.state.can_find_in_active_document() {
            return;
        }
        if !self.state.find.open {
            self.state.toggle_find_bar();
        }
        self.state.text_capture = crate::app_state::TextFieldCapture::None;
        self.state.layout.focused = crate::app_state::FocusedPanel::Editor;
        self.find_inputs.query.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn close_editor_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.find.open = false;
        if self.find_inputs.has_focus(window, cx) {
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    pub(crate) fn handle_find_input_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.state.find.open || !self.find_inputs.has_focus(window, cx) {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let command = mods.control || mods.platform;
        match key {
            "escape" => self.close_editor_find(window, cx),
            "f" if command && !mods.shift && !mods.alt => self.open_editor_find(window, cx),
            "f" if command && mods.shift && !mods.alt => {
                window.focus(&self.focus_handle, cx);
                return false;
            }
            "s" if command && !mods.alt => return false,
            // Component actions and the platform input handler own text,
            // selection, clipboard, and undo while either field is focused.
            _ => return true,
        }
        cx.stop_propagation();
        true
    }
}

pub(crate) fn render(
    state: &HadesNativeState,
    inputs: &FindInputs,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    div()
        .absolute()
        .top_2()
        .right_2()
        .w(px(398.0))
        .max_w(relative(0.94))
        .p_2()
        .rounded(px(6.0))
        .bg(theme.bg_raised)
        .border_1()
        .border_color(theme.border_focus)
        .flex()
        .flex_col()
        .gap_1p5()
        .child(find_row(state, inputs, cx))
        .children(state.find.replace_mode.then(|| replace_row(inputs, cx)))
}

fn find_row(
    state: &HadesNativeState,
    inputs: &FindInputs,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let find = &state.find;
    let theme = &state.theme;
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .child(
            button(
                "editor-find-expand",
                if find.replace_mode { "▾" } else { "▸" },
                "Toggle replace",
            )
            .selected(find.replace_mode)
            .on_click(cx.listener(|app, _, window, cx| {
                app.state.find.replace_mode = !app.state.find.replace_mode;
                if app.state.find.replace_mode {
                    app.find_inputs
                        .replacement
                        .update(cx, |input, cx| input.focus(window, cx));
                } else {
                    app.find_inputs
                        .query
                        .update(cx, |input, cx| input.focus(window, cx));
                }
                cx.notify();
            })),
        )
        .child(
            div().flex_1().min_w(px(100.0)).child(
                Input::new(&inputs.query)
                    .id("editor-find-query")
                    .aria_label("Find in document")
                    .small()
                    .w_full(),
            ),
        )
        .child(matches_label(find, theme))
        .child(
            button("editor-find-prev", "↑", "Previous match").on_click(cx.listener(
                |app, _, _, cx| {
                    app.state.find_prev();
                    cx.notify();
                },
            )),
        )
        .child(
            button("editor-find-next", "↓", "Next match").on_click(cx.listener(|app, _, _, cx| {
                app.state.find_next();
                cx.notify();
            })),
        )
        .child(
            button("editor-find-close", "×", "Close find")
                .on_click(cx.listener(|app, _, window, cx| app.close_editor_find(window, cx))),
        )
        .child(
            button("editor-find-case", "Aa", "Match case")
                .selected(find.case_sensitive)
                .on_click(cx.listener(|app, _, _, cx| {
                    app.state.find.case_sensitive = !app.state.find.case_sensitive;
                    app.state.update_find_matches();
                    cx.notify();
                })),
        )
        .child(
            button("editor-find-word", "Ab", "Match whole word")
                .selected(find.whole_word)
                .on_click(cx.listener(|app, _, _, cx| {
                    app.state.find.whole_word = !app.state.find.whole_word;
                    app.state.update_find_matches();
                    cx.notify();
                })),
        )
        .child(
            button("editor-find-regex", ".*", "Use regular expression")
                .selected(find.regex)
                .on_click(cx.listener(|app, _, _, cx| {
                    app.state.find.regex = !app.state.find.regex;
                    app.state.update_find_matches();
                    cx.notify();
                })),
        )
}

fn matches_label(find: &crate::state::FindState, theme: &Theme) -> impl IntoElement {
    let (message, color) = if find.invalid_regex() {
        ("Invalid regex".into(), theme.status_red)
    } else if find.query.is_empty() {
        (String::new(), theme.text_subtle)
    } else if find.match_count == 0 {
        ("No matches".into(), theme.text_subtle)
    } else {
        (format!("{} matches", find.match_count), theme.text_muted)
    };
    div().text_xs().text_color(color).child(message)
}

fn replace_row(inputs: &FindInputs, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .child(
            div().flex_1().min_w(px(100.0)).child(
                Input::new(&inputs.replacement)
                    .id("editor-find-replacement")
                    .aria_label("Replace with")
                    .small()
                    .tab_index(1)
                    .w_full(),
            ),
        )
        .child(
            button("editor-replace-next", "Replace", "Replace match").on_click(cx.listener(
                |app, _, _, cx| {
                    app.state.replace_next();
                    cx.notify();
                },
            )),
        )
        .child(
            button("editor-replace-all", "Replace All", "Replace all matches").on_click(
                cx.listener(|app, _, _, cx| {
                    app.state.replace_all();
                    cx.notify();
                }),
            ),
        )
}

fn button(id: &'static str, label: &'static str, tooltip: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .label(label)
        .tooltip(tooltip)
}
