use super::*;

impl Workbench {
    fn terminal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .h(px(240.))
            .gap_2()
            .border_t_1()
            .border_color(rgb(0x343746))
            .p_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child("Terminal")
                    .child(
                        Button::new("terminal-toggle")
                            .label(if self.shell.is_some() {
                                "Close shell"
                            } else {
                                "Start shell"
                            })
                            .small()
                            .on_click(cx.listener(|view, _, _, cx| {
                                if view.shell.take().is_some() {
                                    view.shell_text.clear();
                                    cx.notify();
                                } else {
                                    view.start_shell(cx);
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .id("terminal-output")
                    .flex_1()
                    .overflow_y_scroll()
                    .bg(rgb(0x141620))
                    .px_2()
                    .font_family("Menlo")
                    .text_size(px(12.))
                    .child(self.shell_text.clone()),
            )
            .children(self.shell.is_some().then(|| {
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.command).small()),
                    )
                    .child(
                        Button::new("run").small().label("Run").on_click(
                            cx.listener(|view, _, window, cx| view.run_command(window, cx)),
                        ),
                    )
                    .child(
                        Button::new("interrupt")
                            .small()
                            .label("Interrupt")
                            .on_click(cx.listener(|view, _, _, cx| {
                                if let Some(Err(error)) =
                                    view.shell.as_ref().map(|shell| shell.write(vec![3]))
                                {
                                    view.status = error.to_string();
                                    cx.notify();
                                }
                            })),
                    )
            }))
    }

    fn chat(&self, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(width)
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .border_l_1()
            .border_color(rgb(0x343746))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Local AI"),
            )
            .child(
                Input::new(&self.endpoint)
                    .aria_label("Local model server URL")
                    .small(),
            )
            .child(Input::new(&self.model).aria_label("Model ID").small())
            .child(
                div()
                    .id("local-reply")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .text_sm()
                    .child(self.transcript.clone()),
            )
            .child(Input::new(&self.question).aria_label("Ask about your code"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("ask")
                            .label("Ask")
                            .small()
                            .disabled(self.waiting)
                            .on_click(
                                cx.listener(|view, _, window, cx| view.send(false, window, cx)),
                            ),
                    )
                    .child(
                        Button::new("review")
                            .label("Source Review")
                            .small()
                            .disabled(self.waiting || self.file.is_none())
                            .on_click(
                                cx.listener(|view, _, window, cx| view.send(true, window, cx)),
                            ),
                    ),
            )
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width: f32 = window.viewport_size().width.into();
        let chat_width = (width * 0.33).clamp(250., 420.);
        if let Some(shell) = &mut self.shell {
            shell.resize(((width - chat_width - 30.) / 7.8).clamp(20., 240.) as u16);
        }
        let file = self
            .file
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".into());
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x1e1e2e))
            .text_color(rgb(0xcdd6f4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(0x343746))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("VSCodium Rust Workbench Preview"),
                    )
                    .child(
                        Button::new("open")
                            .label("Open")
                            .small()
                            .disabled(self.file_busy)
                            .on_click(cx.listener(|view, _, window, cx| view.open(window, cx))),
                    )
                    .child(
                        Button::new("save")
                            .label("Save")
                            .small()
                            .disabled(self.file_busy)
                            .on_click(cx.listener(|view, _, window, cx| view.save(window, cx))),
                    )
                    .child(div().flex_1().min_w_0().truncate().text_sm().child(file)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div().flex_1().min_h_0().overflow_hidden().child(
                                    Editor::new(&self.document)
                                        .h(relative(1.))
                                        .bordered(false)
                                        .aria_label("Source code"),
                                ),
                            )
                            .child(self.terminal(cx)),
                    )
                    .child(self.chat(px(chat_width), cx)),
            )
            .child(
                div()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .border_t_1()
                    .border_color(rgb(0x343746))
                    .child(self.status.clone()),
            )
    }
}
