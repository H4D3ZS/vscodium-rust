use super::{pill_button, HadesAppView, HadesNativeState};
use gpui_kit::gpui::*;

pub(super) fn render(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let theme = &state.theme;
    let installed = &state.vsx.themes;
    let selected = crate::theme::Theme::builtin_id(&state.settings.theme_name)
        .or_else(|| {
            installed
                .iter()
                .any(|entry| entry.key == state.settings.theme_name)
                .then_some(state.settings.theme_name.as_str())
        })
        .unwrap_or("cursor_dark");
    let choices = crate::theme_ports::THEMES
        .iter()
        .map(|theme| (theme.label.to_string(), theme.id.to_string()))
        .chain(installed.iter().map(|entry| {
            (
                format!("{} · {}", entry.label, entry.extension_id),
                entry.key.clone(),
            )
        }));
    div()
        .flex()
        .flex_wrap()
        .gap_1p5()
        .children(choices.map(|(label, key)| {
            pill_button(
                &label,
                key == selected,
                theme,
                move |this, _window, cx| {
                    this.state.set_theme(&key);
                    cx.notify();
                },
                cx,
            )
        }))
}
