use super::*;

// ─────────────────────────────────────────────────────────────────────────────
pub(super) fn render_gradle_tools(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;

    div()
        .flex()
        .flex_col()
        .flex_1()
        .gap_2p5()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("GRADLE BUILD PIPELINE"),
                )
                .child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child("Variant: debug"),
                ),
        )
        // Task Execution List
        .child(
            div().flex().flex_col().gap_1p5().children(
                [
                    (":app:assembleDebug", "Build debug APK package"),
                    (
                        ":app:installDebug",
                        "Install APK to active running emulator",
                    ),
                    (":app:bundleRelease", "Generate Android App Bundle (.aab)"),
                    (":clean", "Wipe build cache and temporary artifacts"),
                    (":test", "Run JUnit local unit tests"),
                ]
                .into_iter()
                .map(|(task, desc)| {
                    let task_clone = task.to_string();
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .p_2()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .hover(|s| s.bg(theme.bg_hover))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child(task),
                                )
                                .child(div().text_xs().text_color(theme.text_subtle).child(desc)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_1()
                                .rounded(px(3.0))
                                .bg(theme.accent)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.accent_hover))
                                .text_xs()
                                .text_color(rgb(0xffffff))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _e, _w, cx| {
                                        this.execute_terminal_command(&format!(
                                            "./gradlew {}",
                                            task_clone
                                        ));
                                        this.state.layout.bottom_open = true;
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::Play, rgb(0xffffff)))
                                .child("Run"),
                        )
                }),
            ),
        )
}

// ─────────────────────────────────────────────────────────────────────────────
// MOBILE SECURITY & BUG BOUNTY WORKBENCH (IDE Docked Sidebar)
