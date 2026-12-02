use crate::app_state::{FocusedPanel, HadesNativeState};
use crate::theme::Theme;
use crate::ui::icons::{icon_12, icon_14, IconName};
use crate::ui::InferenceStatus;
use crate::HadesAppView;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::gpui::*;

#[derive(Clone, Copy)]
pub(super) struct PanelLayout {
    pub gutter: f32,
    show_send_label: bool,
    show_status_label: bool,
    show_policy_label: bool,
}

impl PanelLayout {
    pub(super) fn new(width: f32) -> Self {
        Self {
            gutter: if width < 320.0 { 8.0 } else { 12.0 },
            show_send_label: width >= 340.0,
            show_status_label: width >= 320.0,
            show_policy_label: width >= 220.0,
        }
    }
}

pub(super) fn render_input(
    state: &HadesNativeState,
    panel: PanelLayout,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let focused = state.layout.focused == FocusedPanel::Composer;
    let empty = state.chat.composer.is_empty();

    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap_1()
        .p_1p5()
        .rounded(px(8.0))
        .bg(theme.bg_composer)
        .border_1()
        .border_color(if focused {
            theme.border_focus
        } else {
            theme.border_subtle
        })
        .child(
            div()
                .id("chat-prompt")
                .w_full()
                .min_w_0()
                .min_h(px(30.0))
                .max_h(px(96.0))
                .overflow_y_scroll()
                .px_1()
                .py_1()
                .text_sm()
                .text_color(if empty {
                    theme.text_muted
                } else {
                    theme.text_primary
                })
                .cursor_text()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        focus_composer(this, window, cx);
                    }),
                )
                .child(if empty {
                    if state.models.agent_mode == ::engine::domain::ai::engine::types::SOURCE_REVIEW_MODE {
                        "Review [[src/file.rs#L20-L80]]".into()
                    } else {
                        "Ask anything…".into()
                    }
                } else {
                    state.chat.composer.clone()
                }),
        )
        .child(render_actions(state, panel, cx))
}

fn render_actions(
    state: &HadesNativeState,
    panel: PanelLayout,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let thinking = state.chat.thinking;
    let can_send = !state.chat.composer.trim().is_empty();
    let model = &state.models.agent_model;
    let model_label = if model.is_empty() {
        "Choose model".into()
    } else {
        model.trim_end_matches(".gguf").replace(['-', '_'], " ")
    };
    let model_tooltip: SharedString = if model.is_empty() {
        "Choose a model".into()
    } else {
        model.clone().into()
    };
    let send_label = if thinking { "Stop" } else { "Send" };
    let send_color = if thinking || can_send {
        theme.text_on_accent
    } else {
        theme.text_muted
    };

    div()
        .flex()
        .items_center()
        .min_w_0()
        .gap_1()
        .child(
            icon_button(
                "chat-context",
                "Add context",
                IconName::Plus,
                theme.accent,
                theme,
            )
            .bg(if state.chat.context_picker_open {
                theme.bg_hover
            } else {
                theme.bg_composer
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    let chat = &mut this.state.chat;
                    chat.context_picker_open = !chat.context_picker_open;
                    chat.mode_picker_open = false;
                    chat.model_picker_open = false;
                    focus_composer(this, window, cx);
                }),
            ),
        )
        .child(
            button("chat-mode", theme)
                .flex_shrink_0()
                .px_1p5()
                .gap_0p5()
                .tooltip(|window, cx| Tooltip::new("Change agent mode").build(window, cx))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.state.toggle_mode_picker();
                        focus_composer(this, window, cx);
                    }),
                )
                .child(state.models.agent_mode.clone())
                .child(icon_12(IconName::ChevronDown, theme.text_muted)),
        )
        .child(
            button("chat-model", theme)
                .flex_1()
                .min_w_0()
                .px_1p5()
                .gap_0p5()
                .tooltip(move |window, cx| Tooltip::new(model_tooltip.clone()).build(window, cx))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.state.toggle_model_picker();
                        if this.state.chat.model_picker_open {
                            this.refresh_byok_models(window, cx);
                        }
                        focus_composer(this, window, cx);
                    }),
                )
                .child(div().flex_1().min_w_0().truncate().child(model_label))
                .child(
                    div()
                        .flex_shrink_0()
                        .child(icon_12(IconName::ChevronDown, theme.text_muted)),
                ),
        )
        .child(
            button("chat-send", theme)
                .flex_shrink_0()
                .justify_center()
                .min_w(px(28.0))
                .gap_1()
                .px_1p5()
                .bg(if thinking {
                    theme.status_red
                } else if can_send {
                    theme.accent
                } else {
                    theme.bg_raised
                })
                .text_color(send_color)
                .tooltip(move |window, cx| Tooltip::new(send_label).build(window, cx))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        if this.state.chat.thinking {
                            this.state.cancel_ai_turn();
                        } else if !this.state.chat.composer.trim().is_empty() {
                            let prompt = this.state.chat.composer.clone();
                            if let Some(action) = this.state.slash_selection(&prompt) {
                                this.state.chat.close_pickers();
                                this.state.run_slash_command(action);
                            } else {
                                this.state.send_ai_prompt(&prompt);
                            }
                        }
                        focus_composer(this, window, cx);
                    }),
                )
                .child(icon_14(
                    if thinking {
                        IconName::Square
                    } else {
                        IconName::Send
                    },
                    send_color,
                ))
                .children(panel.show_send_label.then_some(send_label)),
        )
}

pub(super) fn render_footer(
    state: &HadesNativeState,
    panel: PanelLayout,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let auto = state.chat.yolo;
    let policy = if auto {
        "Auto-approve"
    } else {
        "Require approval"
    };
    let policy_color = if auto {
        theme.status_green
    } else {
        theme.text_muted
    };
    let status = state.inference_health.status.label();
    let status_color = match state.inference_health.status {
        InferenceStatus::Connected => theme.status_green,
        InferenceStatus::Checking => theme.status_yellow,
        InferenceStatus::Disconnected => theme.status_red,
    };

    div()
        .flex()
        .items_center()
        .min_w_0()
        .gap_1()
        .child(
            button("chat-approval", theme)
                .min_w_0()
                .px_1()
                .gap_1()
                .text_color(policy_color)
                .tooltip(move |window, cx| Tooltip::new(policy).build(window, cx))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.state.chat.yolo = !this.state.chat.yolo;
                        this.state.sync_auto_mode();
                        cx.notify();
                    }),
                )
                .child(icon_12(
                    if auto { IconName::Check } else { IconName::Eye },
                    policy_color,
                ))
                .children(
                    panel
                        .show_policy_label
                        .then(|| div().min_w_0().truncate().child(policy)),
                ),
        )
        .child(div().flex_1().min_w_0())
        .child(
            icon_button(
                "chat-reasoning",
                "Show reasoning",
                IconName::Brain,
                if state.chat.reasoning_active {
                    theme.accent
                } else {
                    theme.text_muted
                },
                theme,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.state.chat.reasoning_active = !this.state.chat.reasoning_active;
                    cx.notify();
                }),
            ),
        )
        .child(
            icon_button(
                "chat-vision",
                "Attach editor vision context",
                IconName::Eye,
                if state.vision_chat_enabled {
                    theme.accent
                } else {
                    theme.text_muted
                },
                theme,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.state.toggle_vision_chat();
                    if this.state.vision_chat_enabled {
                        this.state.chat.composer.push_str("@Vision ");
                    }
                    focus_composer(this, window, cx);
                }),
            ),
        )
        .child(
            icon_button(
                "chat-clear",
                "Clear conversation",
                IconName::Trash,
                theme.text_muted,
                theme,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.state.clear_chat();
                    cx.notify();
                }),
            ),
        )
        .child(
            button("chat-connection", theme)
                .flex_shrink_0()
                .px_1p5()
                .gap_1()
                .tooltip(move |window, cx| Tooltip::new(status).build(window, cx))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.state.toggle_inference_health();
                        cx.notify();
                    }),
                )
                .child(div().size(px(6.0)).rounded_full().bg(status_color))
                .children(panel.show_status_label.then_some(status)),
        )
}

pub(super) fn render_context_picker(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_sm()
                .text_color(theme.text_primary)
                .child("Add context"),
        )
        .children(
            [
                (
                    "context-codebase",
                    "Codebase",
                    "@Codebase ",
                    IconName::Sparkles,
                ),
                ("context-docs", "Docs", "@Docs ", IconName::FileText),
                ("context-web", "Web", "@Web ", IconName::Globe),
                ("context-file", "Files", "@", IconName::FileCode),
            ]
            .into_iter()
            .map(|(id, label, mention, icon)| {
                button(id, theme)
                    .gap_2()
                    .px_2()
                    .child(icon_12(icon, theme.accent))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.state.chat.context_picker_open = false;
                            if !this.state.chat.composer.is_empty()
                                && !this.state.chat.composer.ends_with(char::is_whitespace)
                            {
                                this.state.chat.composer.push(' ');
                            }
                            this.state.chat.composer.push_str(mention);
                            focus_composer(this, window, cx);
                        }),
                    )
            }),
        )
        .child(div().pt_2().text_xs().text_color(theme.text_muted).child("Quick prompts"))
        .children([
            ("prompt-review", "Review the codebase", IconName::Shield,
                "Audit the active workspace for potential bugs, security issues, and dead code. Provide actionable findings."),
            ("prompt-diagnose", "Diagnose an error", IconName::Wrench,
                "Inspect compiler diagnostics or build logs, identify root causes, and propose fixes."),
            ("prompt-build", "Build and test", IconName::Box,
                "Run cargo check and verify all modules build and tests pass cleanly."),
            ("prompt-commit", "Draft a commit message", IconName::GitCommitHorizontal,
                "Inspect git status and diff, then draft a clear commit message."),
        ].into_iter().map(|(id, label, icon, prompt)| {
            button(id, theme).gap_2().px_2()
                .child(icon_12(icon, theme.accent))
                .child(div().min_w_0().truncate().child(label))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                    this.state.chat.close_pickers();
                    this.state.send_ai_prompt(prompt);
                    focus_composer(this, window, cx);
                }))
        }))
}

fn button(id: &'static str, theme: &Theme) -> Stateful<Div> {
    let hover = theme.bg_hover;
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(24.0))
        .rounded(px(4.0))
        .text_xs()
        .text_color(theme.text_muted)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
}

fn icon_button(
    id: &'static str,
    label: &'static str,
    icon: IconName,
    color: Rgba,
    theme: &Theme,
) -> Stateful<Div> {
    button(id, theme)
        .flex_shrink_0()
        .w(px(24.0))
        .justify_center()
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        .child(icon_12(icon, color))
}

fn focus_composer(this: &mut HadesAppView, window: &mut Window, cx: &mut Context<HadesAppView>) {
    this.state.layout.focused = FocusedPanel::Composer;
    window.focus(&this.focus_handle, cx);
    cx.notify();
}
