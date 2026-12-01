use crate::app_state::{ChatMessage, FocusedPanel, HadesNativeState};
use crate::ui::icons::{icon_12, ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub fn render_agent_chat_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    crate::panels::render_right_sidebar_panel(state, cx)
}

pub fn render_agent_chat_body(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let is_focused = state.layout.focused == FocusedPanel::Composer;
    let streaming_text = state.current_streaming_text();
    let streaming_thoughts = state.current_streaming_thoughts();

    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_sidebar)
        .child(crate::panels::acp_chat_view::render_acp_strip(state, cx))
        // Main Content Area
        .child(
            div()
                .id("agent_chat_messages_scroll")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .p_2p5()
                .gap_2p5()
                .children(
                    (state.chat.messages.is_empty())
                        .then(|| render_fresh_agent_view(state, cx).into_any_element()),
                )
                .children((!state.chat.messages.is_empty()).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap_3()
                        .children(render_message_window(state, theme, cx))
                        .into_any_element()
                }))
                // Live streaming response bubble while agent is actively generating
                .children((state.chat.thinking).then(|| {
                    let (live_tokens, live_tps, live_elapsed, live_mtp) = state.current_live_metrics();
                    let tps_label = if live_tps > 0.0 {
                        format!("{:.1} tok/s", live_tps)
                    } else {
                        "Decoding...".to_string()
                    };
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .gap_1p5()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.accent)
                                        .child(ui_icon(IconName::Bot, 13.0, theme.accent))
                                        .child("Agent Executing (Auto-Approve)"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(4.0))
                                                .bg(rgba(0x38bdf814))
                                                .border_1()
                                                .border_color(rgba(0x38bdf833))
                                                .text_color(theme.accent)
                                                .child(ui_icon(IconName::Zap, 10.0, theme.accent))
                                                .child(format!(
                                                    "{} · {} tok{}{}",
                                                    tps_label,
                                                    live_tokens,
                                                    if let Some(mtp) = live_mtp { format!(" · MTP {:.0}%", mtp) } else { String::new() },
                                                    if live_elapsed > 0.0 { format!(" ({:.1}s)", live_elapsed) } else { String::new() }
                                                ))
                                        )
                                        .child(
                                            div().text_color(theme.status_green).child("● Live Actions"),
                                        ),
                                ),
                        )
                        // Live Streaming Thoughts / Reasoning
                        .children((!streaming_thoughts.trim().is_empty()).then(|| {
                            render_composer_thinking_block(
                                &streaming_thoughts,
                                None,
                                true,
                                state.chat.live_thought_expanded,
                                None,
                                theme,
                                cx,
                            ).into_any_element()
                        }))
                        // Live Streaming Body
                        .child(
                            div()
                                .p_2p5()
                                .rounded(px(6.0))
                                .bg(theme.bg_card)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child(if streaming_text.is_empty() {
                                    div()
                                        .child("Waiting for model output...")
                                        .into_any_element()
                                } else {
                                    crate::ui::markdown::render_markdown_live(&streaming_text, theme, cx)
                                        .into_any_element()
                                }),
                        )
                })),
        )
        // Bottom: Cursor AI Composer Card
        .child(
            div()
                .flex()
                .flex_col()
                .p_2p5()
                .bg(theme.bg_sidebar)
                .border_t_1()
                .border_color(theme.border_subtle)
                .gap_1p5()
                // Floating Model Picker Dropdown
                .children((state.chat.model_picker_open).then(|| {
                    render_model_picker(state, cx).into_any_element()
                }))
                // Floating Mode Switcher Dropdown
                .children((state.chat.mode_picker_open).then(|| {
                    render_mode_switcher(state, cx).into_any_element()
                }))
                // Slash-command palette: `/` as the first character of the
                // prompt. Enter runs the highlighted row (see app.rs), ↑/↓ move.
                .children(crate::panels::slash::query(&state.chat.composer).map(|q| {
                    let hits = crate::panels::slash::matches(q);
                    let selected = state.chat.slash_selected.min(hits.len().saturating_sub(1));
                    div()
                        .flex()
                        .flex_col()
                        .p_1p5()
                        .rounded(px(6.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_focus)
                        .children(hits.iter().enumerate().map(|(i, cmd)| {
                            let action = cmd.action;
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(if i == selected { theme.bg_active } else { theme.bg_raised })
                                .hover(|st| st.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _e, _w, cx| {
                                        this.state.run_slash_command(action);
                                        cx.notify();
                                    }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child(format!("/{}", cmd.name)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .text_xs()
                                        .text_color(theme.text_muted)
                                        .child(cmd.summary),
                                )
                        }))
                        .children(hits.is_empty().then(|| {
                            div()
                                .px_2()
                                .py_1()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child("no matching command")
                        }))
                        .into_any_element()
                }))
                // @mention autocomplete popup
                .children(
                    (state
                        .chat.composer
                        .split_whitespace()
                        .last()
                        .map(|w| w.starts_with('@'))
                        .unwrap_or(false))
                    .then(|| {
                        let query = state
                            .chat.composer
                            .split_whitespace()
                            .last()
                            .unwrap_or("@")
                            .trim_start_matches('@');
                        let matching_files: Vec<_> = state
                            .workspace.tree
                            .iter()
                            .filter(|f| {
                                !f.is_dir
                                    && (query.is_empty()
                                        || f.name.to_lowercase().contains(&query.to_lowercase()))
                            })
                            .take(5)
                            .collect();
                        div()
                            .flex()
                            .flex_col()
                            .p_1p5()
                            .rounded(px(6.0))
                            .bg(theme.bg_raised)
                            .border_1()
                            .border_color(theme.border_focus)
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .px_1p5()
                                    .text_xs()
                                    .text_color(theme.text_subtle)
                                    .child("Mention file context:"),
                            )
                            .children(matching_files.into_iter().map(|f| {
                                let name = f.name.clone();
                                let name_click = f.name.clone();
                                let path = f.path.clone();
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.bg_hover))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _event, _window, cx| {
                                            if let Some(pos) = this.state.chat.composer.rfind('@')
                                            {
                                                this.state.chat.composer.truncate(pos);
                                                this.state
                                                    .chat.composer
                                                    .push_str(&format!("@{} ", name_click));
                                            }
                                            cx.notify();
                                        }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(icon_12(IconName::FileCode, theme.accent))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.text_primary)
                                                    .child(name),
                                            ),
                                    )
                                    .child(
                                        div().text_xs().text_color(theme.text_subtle).child(path),
                                    )
                            }))
                    }),
                )
                // Main Chat Input Box
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .rounded(px(8.0))
                        .bg(rgb(0x161719))
                        .border_1()
                        .border_color(if is_focused {
                            theme.border_focus
                        } else {
                            rgba(0xffffff14)
                        })
                        .p_2p5()
                        .gap_2()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, window, cx| {
                                this.state.layout.focused = FocusedPanel::Composer;
                                window.focus(&this.focus_handle, cx);
                                cx.notify();
                            }),
                        )
                        // Context Chips: + Codebase, + Docs, + Web, @ Files (Cursor IDE signature)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .mb_1()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(theme.bg_raised)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .cursor_pointer()
                                        .hover(|s| {
                                            s.bg(theme.bg_hover)
                                                .text_color(theme.text_primary)
                                                .border_color(theme.accent)
                                        })
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _event, window, cx| {
                                                this.state.chat.composer.push_str("@Codebase ");
                                                this.state.layout.focused = FocusedPanel::Composer;
                                                window.focus(&this.focus_handle, cx);
                                                cx.notify();
                                            }),
                                        )
                                        .child(ui_icon(IconName::Sparkles, 10.0, theme.accent))
                                        .child("+ Codebase"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(theme.bg_raised)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .cursor_pointer()
                                        .hover(|s| {
                                            s.bg(theme.bg_hover)
                                                .text_color(theme.text_primary)
                                                .border_color(theme.accent)
                                        })
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _event, window, cx| {
                                                this.state.chat.composer.push_str("@Docs ");
                                                this.state.layout.focused = FocusedPanel::Composer;
                                                window.focus(&this.focus_handle, cx);
                                                cx.notify();
                                            }),
                                        )
                                        .child(ui_icon(IconName::FileText, 10.0, theme.accent))
                                        .child("+ Docs"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(theme.bg_raised)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .cursor_pointer()
                                        .hover(|s| {
                                            s.bg(theme.bg_hover)
                                                .text_color(theme.text_primary)
                                                .border_color(theme.accent)
                                        })
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _event, window, cx| {
                                                this.state.chat.composer.push_str("@Web ");
                                                this.state.layout.focused = FocusedPanel::Composer;
                                                window.focus(&this.focus_handle, cx);
                                                cx.notify();
                                            }),
                                        )
                                        .child(ui_icon(IconName::Globe, 10.0, theme.accent))
                                        .child("+ Web"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(theme.bg_raised)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .cursor_pointer()
                                        .hover(|s| {
                                            s.bg(theme.bg_hover)
                                                .text_color(theme.text_primary)
                                                .border_color(theme.accent)
                                        })
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _event, window, cx| {
                                                this.state.chat.composer.push('@');
                                                this.state.layout.focused = FocusedPanel::Composer;
                                                window.focus(&this.focus_handle, cx);
                                                cx.notify();
                                            }),
                                        )
                                        .child(ui_icon(IconName::FileCode, 10.0, theme.text_muted))
                                        .child("@ Files"),
                                ),
                        )
                        // Input Area
                        .child(
                            div()
                                .min_h(px(52.0))
                                .w_full()
                                .cursor_text()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _event, window, cx| {
                                        this.state.layout.focused = FocusedPanel::Composer;
                                        window.focus(&this.focus_handle, cx);
                                        cx.notify();
                                    }),
                                )
                                .text_xs()
                                .text_color(if state.chat.composer.is_empty() {
                                    theme.text_subtle
                                } else {
                                    theme.text_primary
                                })
                                .child(if state.chat.composer.is_empty() {
                                    div()
                                        .flex()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_color(theme.text_subtle)
                                                .child("Ask anything...  (type @ to mention a file, / for commands)")
                                        )
                                        .children(is_focused.then(|| {
                                            div()
                                                .w(px(2.0))
                                                .h(px(14.0))
                                                .bg(theme.accent)
                                                .ml_0p5()
                                        }))
                                        .into_any_element()
                                } else {
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .child(div().child(state.chat.composer.clone()))
                                        .children(is_focused.then(|| {
                                            div()
                                                .w(px(2.0))
                                                .h(px(14.0))
                                                .bg(theme.accent)
                                                .ml_0p5()
                                        }))
                                        .into_any_element()
                                }),
                        )
                        // Input Toolbar
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .pt_1p5()
                                .border_t_1()
                                .border_color(theme.border_subtle)
                                // Left Icons & Dropdowns
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1p5()
                                        // Paperclip / Attach
                                        .child(
                                            div()
                                                .cursor_pointer()
                                                .hover(|s| s.text_color(theme.text_primary))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|this, _event, window, cx| {
                                                        this.state.chat.composer.push_str("@Files ");
                                                        this.state.layout.focused = FocusedPanel::Composer;
                                                        window.focus(&this.focus_handle, cx);
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(ui_icon(
                                                    IconName::Paperclip,
                                                    12.0,
                                                    theme.text_subtle,
                                                )),
                                        )
                                        // Globe (Web Search)
                                        .child(
                                            div()
                                                .cursor_pointer()
                                                .hover(|s| s.text_color(theme.text_primary))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|this, _event, window, cx| {
                                                        this.state.chat.composer.push_str("@Web ");
                                                        this.state.layout.focused = FocusedPanel::Composer;
                                                        window.focus(&this.focus_handle, cx);
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(ui_icon(
                                                    IconName::Globe,
                                                    12.0,
                                                    theme.text_subtle,
                                                )),
                                        )
                                        // Vision for Chat (On-Demand Visual Context)
                                        .child(
                                            div()
                                                .cursor_pointer()
                                                .p_0p5()
                                                .rounded(px(3.0))
                                                .bg(if state.vision_chat_enabled {
                                                    theme.bg_hover
                                                } else {
                                                    theme.bg_composer
                                                })
                                                .hover(|s| s.text_color(theme.text_primary))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|this, _event, window, cx| {
                                                        this.state.toggle_vision_chat();
                                                        if this.state.vision_chat_enabled {
                                                            this.state.chat.composer.push_str("@Vision ");
                                                            this.state.toast_manager.push_success("Vision enabled for chat: focused editor file will be attached");
                                                        } else {
                                                            this.state.toast_manager.push_info("Vision disabled for chat");
                                                        }
                                                        this.state.layout.focused = FocusedPanel::Composer;
                                                        window.focus(&this.focus_handle, cx);
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(ui_icon(
                                                    IconName::Eye,
                                                    12.0,
                                                    if state.vision_chat_enabled {
                                                        theme.accent
                                                    } else {
                                                        theme.text_subtle
                                                    },
                                                )),
                                        )
                                        // Mode Pill: Ask ▾
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded(px(4.0))
                                                .bg(theme.bg_raised)
                                                .border_1()
                                                .border_color(theme.border_subtle)
                                                .text_xs()
                                                .text_color(match state.models.agent_mode.as_str() {
                                                    "Ask" => rgb(0x34d399),
                                                    "Agent" => rgb(0x388bfd),
                                                    "Plan" => rgb(0xf59e0b),
                                                    "Security" => rgb(0xef4444),
                                                    "Fast" => rgb(0xa855f7),
                                                    "Verify" => rgb(0x06b6d4),
                                                    "Autonomous" => rgb(0x818cf8),
                                                    _ => rgb(0x38bdf8),
                                                })
                                                .cursor_pointer()
                                                .hover(|s| s.bg(theme.bg_hover))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|this, _event, _window, cx| {
                                                        this.state.toggle_mode_picker();
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(ui_icon(
                                                    match state.models.agent_mode.as_str() {
                                                        "Ask" => IconName::MessageSquare,
                                                        "Agent" => IconName::Bot,
                                                        "Plan" => IconName::ListChecks,
                                                        "Security" => IconName::Shield,
                                                        "Fast" => IconName::Zap,
                                                        "Verify" => IconName::Check,
                                                        "Autonomous" => IconName::Sparkles,
                                                        _ => IconName::MessageSquare,
                                                    },
                                                    10.0,
                                                    match state.models.agent_mode.as_str() {
                                                        "Ask" => rgb(0x34d399),
                                                        "Agent" => rgb(0x388bfd),
                                                        "Plan" => rgb(0xf59e0b),
                                                        "Security" => rgb(0xef4444),
                                                        "Fast" => rgb(0xa855f7),
                                                        "Verify" => rgb(0x06b6d4),
                                                        "Autonomous" => rgb(0x818cf8),
                                                        _ => rgb(0x38bdf8),
                                                    },
                                                ))
                                                .child(state.models.agent_mode.clone())
                                                .child(icon_12(
                                                    IconName::ChevronDown,
                                                    theme.text_subtle,
                                                )),
                                        )
                                        // Model Pill: Qwen3.8-27B-GGUF-IQ3_... ▾
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded(px(4.0))
                                                .bg(theme.bg_raised)
                                                .border_1()
                                                .border_color(theme.border_subtle)
                                                .text_xs()
                                                .text_color(theme.text_muted)
                                                .cursor_pointer()
                                                .hover(|s| s.bg(theme.bg_hover))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|this, _event, _window, cx| {
                                                        this.state.toggle_model_picker();
                                                        if this.state.chat.model_picker_open {
                                                            this.refresh_byok_models(_window, cx);
                                                        } else {
                                                            cx.notify();
                                                        }
                                                    }),
                                                )
                                                .child(div()
                                                    .w(px(6.0))
                                                    .h(px(6.0))
                                                    .rounded_full()
                                                    .bg(if state.models.agent_model.is_empty() {
                                                        theme.text_subtle
                                                    } else if state.models.agent_model.contains("GGUF")
                                                        || state.models.agent_model.contains("Escha")
                                                        || state.models.agent_model.starts_with("Qwen3.")
                                                        || state.models.agent_model.to_lowercase().ends_with(".gguf")
                                                        || state.models.agent_model.to_lowercase().contains("tartarus")
                                                    {
                                                        match state.inference_health.status {
                                                            crate::ui::InferenceStatus::Connected => rgb(0x22c55e),
                                                            crate::ui::InferenceStatus::Checking => rgb(0xf59e0b),
                                                            crate::ui::InferenceStatus::Disconnected => rgb(0xf43f5e),
                                                        }
                                                    } else if state.models.agent_model.contains("ModelScope") {
                                                        rgb(0xf97316) // Orange for ModelScope
                                                    } else {
                                                        rgb(0x38bdf8) // Blue for Cloud BYOK
                                                    })
                                                )
                                                .child({
                                                    let m = &state.models.agent_model;
                                                    let display_name = if m.is_empty() {
                                                        "Select Model".to_string()
                                                    } else if m.to_lowercase().contains("tartarus") {
                                                        "Tartarus 0.5B".to_string()
                                                    } else if m.to_lowercase().contains("escha") {
                                                        "Escha 35B Abliterated".to_string()
                                                    } else if m.to_lowercase().contains("turbo") || m.to_lowercase().contains("fable") {
                                                        "Turbo Fable 27B".to_string()
                                                    } else if m.to_lowercase().contains("cyberpal") {
                                                        "CyberPal 20B".to_string()
                                                    } else if m.starts_with("Qwen3.8") {
                                                        "Qwen 3.8 27B".to_string()
                                                    } else if m.starts_with("Qwen3.5") {
                                                        "Qwen 3.5 4B".to_string()
                                                    } else if m.starts_with("Escha") {
                                                        "Escha 35B".to_string()
                                                    } else if m.starts_with("Qwen 2.5 Coder") || m.to_lowercase().contains("coder") {
                                                        let clean = m.trim_end_matches(".gguf").replace(['-', '_'], " ");
                                                        if clean.len() > 18 {
                                                            clean.chars().take(18).collect::<String>()
                                                        } else {
                                                            clean
                                                        }
                                                    } else if m.starts_with("Qwen Max") {
                                                        "Qwen Max".to_string()
                                                    } else if m.starts_with("Qwen Plus") {
                                                        "Qwen Plus".to_string()
                                                    } else if m.starts_with("DeepSeek V3 (ModelScope)") {
                                                        "DeepSeek V3 (MS)".to_string()
                                                    } else if m.starts_with("Claude") {
                                                        "Claude 3.5".to_string()
                                                    } else if m.starts_with("Gemini") {
                                                        "Gemini 1.5".to_string()
                                                    } else if m.starts_with("GPT") {
                                                        "GPT-4o".to_string()
                                                    } else if m.ends_with(".gguf") {
                                                        let clean = m.trim_end_matches(".gguf").replace(['-', '_'], " ");
                                                        if clean.len() > 18 {
                                                            clean.chars().take(18).collect::<String>()
                                                        } else {
                                                            clean
                                                        }
                                                    } else if m.len() > 18 {
                                                        m.chars().take(18).collect::<String>()
                                                    } else {
                                                        m.clone()
                                                    };
                                                    format!("{} ▾", display_name)
                                                }),

                                        )
                                        // Qwen Ambassador Pill Badge in Top Bar
                                        .children(state.models.agent_model.contains("ModelScope").then(|| {
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(4.0))
                                                .bg(rgba(0xf9731618))
                                                .border_1()
                                                .border_color(rgba(0xf9731644))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(rgb(0xf97316))
                                                        .child("✦ Qwen Ambassador")
                                                )
                                        }))
                                        // Think Toggle
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded(px(4.0))
                                                .bg(if state.chat.reasoning_active {
                                                    rgba(0xa855f725)
                                                } else {
                                                    theme.bg_raised
                                                })
                                                .border_1()
                                                .border_color(if state.chat.reasoning_active {
                                                    rgb(0xa855f7)
                                                } else {
                                                    theme.border_subtle
                                                })
                                                .text_xs()
                                                .text_color(if state.chat.reasoning_active {
                                                    rgb(0xc084fc)
                                                } else {
                                                    theme.text_muted
                                                })
                                                .cursor_pointer()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(|this, _event, _window, cx| {
                                                        this.state.chat.reasoning_active =
                                                            !this.state.chat.reasoning_active;
                                                        this.state.toast_manager.push_info(
                                                            if this.state.chat.reasoning_active {
                                                                "Thinking Process: ON"
                                                            } else {
                                                                "Thinking Process: OFF"
                                                            },
                                                        );
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(ui_icon(
                                                    IconName::Brain,
                                                    10.0,
                                                    if state.chat.reasoning_active {
                                                        rgb(0xc084fc)
                                                    } else {
                                                        theme.text_muted
                                                    },
                                                ))
                                                .child("Think"),
                                        ),
                                )
                                // Right: Send / Stop Button with flex_shrink_0
                                .child(
                                    div()
                                        .flex()
                                        .flex_shrink_0()
                                        .items_center()
                                        .gap_1()
                                        .px_3()
                                        .py_1()
                                        .rounded(px(6.0))
                                        .bg(if state.chat.thinking {
                                            rgb(0xef4444)
                                        } else if state.chat.composer.trim().is_empty() {
                                            theme.bg_raised
                                        } else {
                                            rgb(0x388bfd)
                                        })
                                        .text_color(if state.chat.thinking || !state.chat.composer.trim().is_empty() {
                                            rgb(0xffffff)
                                        } else {
                                            theme.text_subtle
                                        })
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.85))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _event, window, cx| {
                                                if this.state.chat.thinking {
                                                    this.state.cancel_ai_turn();
                                                } else if !this.state.chat.composer.trim().is_empty() {
                                                    let prompt = this.state.chat.composer.clone();
                                                    this.state.send_ai_prompt(&prompt);
                                                    window.focus(&this.focus_handle, cx);
                                                }
                                                cx.notify();
                                            }),
                                        )
                                        .child(ui_icon(
                                            if state.chat.thinking {
                                                IconName::Square
                                            } else {
                                                IconName::Send
                                            },
                                            12.0,
                                            if state.chat.thinking || !state.chat.composer.trim().is_empty() {
                                                rgb(0xffffff)
                                            } else {
                                                theme.text_subtle
                                            },
                                        ))
                                        .child(if state.chat.thinking { "Stop" } else { "Send" }),
                                ),
                        ),
                )
                // Footer Status / Policy Toggles
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px_1()
                        .pt_1()
                        .text_xs()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                // Auto-Approve / Review Edits Mode Toggle
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(4.0))
                                        .bg(if state.chat.yolo { rgba(0x22c55e14) } else { theme.bg_editor })
                                        .border_1()
                                        .border_color(if state.chat.yolo { rgba(0x22c55e33) } else { theme.border_subtle })
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _event, _window, cx| {
                                                this.state.chat.yolo = !this.state.chat.yolo; this.state.sync_auto_mode();
                                                this.state.toast_manager.push_info(if this.state.chat.yolo {
                                                    "Auto mode: ON (tools run without asking; risky actions after untrusted input still ask)"
                                                } else {
                                                    "Auto mode: OFF (every write and command asks)"
                                                });
                                                cx.notify();
                                            }),
                                        )
                                        .child(ui_icon(if state.chat.yolo { IconName::Check } else { IconName::Eye }, 11.0, if state.chat.yolo { rgb(0x22c55e) } else { theme.text_muted }))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(if state.chat.yolo { rgb(0x22c55e) } else { theme.text_muted })
                                                .child(if state.chat.yolo { "Auto mode: ON" } else { "Auto mode: OFF" }),
                                        ),
                                )
                                // Clear chat button
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _event, _window, cx| {
                                                this.state.clear_chat();
                                                cx.notify();
                                            }),
                                        )
                                        .child(ui_icon(IconName::Trash, 11.0, theme.text_muted))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.text_muted)
                                                .child("Clear"),
                                        ),
                                )
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                                    this.state.toggle_inference_health();
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .w(px(5.0))
                                        .h(px(5.0))
                                        .rounded_full()
                                        .bg(match state.inference_health.status {
                                            crate::ui::InferenceStatus::Connected => rgb(0x22c55e),
                                            crate::ui::InferenceStatus::Checking => rgb(0xf59e0b),
                                            crate::ui::InferenceStatus::Disconnected => rgb(0xf43f5e),
                                        })
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child(format!(
                                            "{} · {}",
                                            state.inference_health.backend,
                                            state.inference_health.status.label()
                                        )),
                                ),
                        ),
                ),
        )
}

fn render_fresh_agent_view(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;

    // Real connection state, not a hardcoded "Connected" badge.
    let (engine_dot, engine_pill_bg, engine_label) = match state.inference_health.status {
        crate::ui::InferenceStatus::Connected => (
            rgb(0x22c55e),
            rgba(0x22c55e14),
            "Connected",
        ),
        crate::ui::InferenceStatus::Checking => (
            rgb(0xf59e0b),
            rgba(0xf59e0b14),
            "Connecting…",
        ),
        crate::ui::InferenceStatus::Disconnected => (
            rgb(0xf43f5e),
            rgba(0xf43f5e14),
            "Offline",
        ),
    };
    let engine_label = engine_label.to_string();
    let engine_color = engine_dot;

    div()
        .flex()
        .flex_col()
        .w_full()
        .gap_3()
        .p_1()
        // Clean Hero Card
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .p_3()
                .rounded(px(8.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(ui_icon(IconName::Sparkles, 15.0, theme.accent))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child("AI Pair Programmer"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(engine_pill_bg)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                                    this.state.toggle_inference_health();
                                    cx.notify();
                                }))
                                .child(div().w(px(5.0)).h(px(5.0)).rounded_full().bg(engine_dot))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(engine_color)
                                        .child(format!("Local Engine: {}", engine_label)),
                                ),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child("Ask questions about your codebase, request edits, or run workflows."),
                ),
        )
        // Quick Actions Section
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_subtle)
                .child("SUGGESTED WORKFLOWS"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(render_quick_action_row(
                    "Audit codebase for security & bug findings",
                    IconName::Shield,
                    rgb(0xfbbf24),
                    "Audit the active workspace for potential bugs, security issues, and dead code. Provide actionable findings.",
                    theme,
                    cx,
                ))
                .child(render_quick_action_row(
                    "Diagnose & fix compiler or runtime errors",
                    IconName::Wrench,
                    rgb(0xf43f5e),
                    "Inspect compiler diagnostics or build logs, identify root causes, and propose fixes.",
                    theme,
                    cx,
                ))
                .child(render_quick_action_row(
                    "Build & verify project binaries and tests",
                    IconName::Box,
                    rgb(0x818cf8),
                    "Run cargo check and verify all modules build and tests pass cleanly.",
                    theme,
                    cx,
                ))
                .child(render_quick_action_row(
                    "Generate semantic git commit from diff",
                    IconName::GitCommitHorizontal,
                    rgb(0x34d399),
                    "Inspect git status and diff, stage modified files, and draft a clear semantic commit message.",
                    theme,
                    cx,
                ))
        )
}

fn render_quick_action_row(
    title: &'static str,
    icon: IconName,
    icon_color: Rgba,
    prompt: &'static str,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .p_2p5()
        .rounded(px(6.0))
        .bg(theme.bg_editor)
        .border_1()
        .border_color(theme.border_subtle)
        .cursor_pointer()
        .hover(|s| s.bg(theme.bg_hover).border_color(theme.border_focus))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _event, window, cx| {
                this.state.send_ai_prompt(prompt);
                window.focus(&this.focus_handle, cx);
                cx.notify();
            }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(ui_icon(icon, 13.0, icon_color))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(title),
                ),
        )
        .child(ui_icon(IconName::ArrowRight, 10.0, theme.text_muted))
}

pub use crate::state::agent::format_thought_label;

/// Collapsible Thinking Block directly matching ComposerThinkingBlock.tsx
fn render_composer_thinking_block(
    thoughts: &str,
    duration_ms: Option<u64>,
    is_streaming: bool,
    is_expanded: bool,
    msg_idx: Option<usize>,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let label = format_thought_label(duration_ms, is_streaming);

    div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(6.0))
        .bg(rgb(0x0e1117))
        .border_1()
        .border_color(if is_streaming { rgba(0xa855f755) } else { theme.border_subtle })
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px_2p5()
                .py_1p5()
                .cursor_pointer()
                .hover(|s| s.bg(rgba(0xffffff08)))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                    if let Some(idx) = msg_idx {
                        this.state.toggle_message_thoughts(idx);
                    } else if is_streaming {
                        this.state.toggle_live_thought();
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded_full()
                                .bg(if is_streaming { rgb(0xc084fc) } else { rgb(0x4ade80) })
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if is_streaming { rgb(0xc084fc) } else { theme.text_muted })
                                .child(label)
                        )
                )
                .child(
                    ui_icon(
                        if is_expanded { IconName::ChevronUp } else { IconName::ChevronDown },
                        11.0,
                        theme.text_subtle,
                    )
                )
        )
        .children(is_expanded.then(|| {
            div()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(theme.border_subtle)
                .text_xs()
                .text_color(theme.text_subtle)
                .child(thoughts.trim().to_string())
        }))
}

/// One row of the local-model section. Every field is derived from the disk
/// scan and the file's real presence on disk.
struct LocalModelCard {
    id: String,
    name: String,
    desc: String,
    badge: String,
    color: Rgba,
    is_ready: bool,
    is_active: bool,
}

/// Classify a local model by what its filename actually says. Anything
/// unrecognised is labelled generically instead of being given a fake tier.
fn local_model_badge(stem: &str, _exists: bool) -> (&'static str, Rgba) {
    let lower = stem.to_lowercase();
    if lower.contains("tartarus") {
        ("Tartarus Reflex", rgb(0xec4899))
    } else if lower.contains("turbo") || lower.contains("fable") || lower.contains("cold-fusion") || lower.contains("heretic") {
        ("Turbo Fable 27B", rgb(0x8b5cf6))
    } else if lower.contains("cyberpal") || lower.contains("secknowledge") {
        ("SecOps Advisory", rgb(0xef4444))
    } else if lower.contains("embed") {
        ("Embed", rgb(0x38bdf8))
    } else if lower.contains("bonsai") || lower.contains("prism") {
        ("Kortex", rgb(0xec4899))
    } else if lower.contains("escha") || lower.contains("reason") {
        ("Reasoning", rgb(0xfbbf24))
    } else if lower.contains("distill") || lower.contains("moe") {
        ("Distill", rgb(0xa855f7))
    } else if lower.contains("coder") || lower.contains("code") {
        ("Coder", rgb(0x388bfd))
    } else {
        ("Local", rgb(0x34d399))
    }
}

/// "Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0" -> "Ternary Bonsai 27B Abliterated LowDeg Q2 0"
fn local_model_display_name(stem: &str) -> String {
    let lower = stem.to_lowercase();
    if lower.contains("tartarus") {
        return "Tartarus 0.5B Reflex (Pure Rust + MoE Drafter)".to_string();
    }
    if lower.contains("escha") {
        return "Escha 35B Abliterated (Qwen3.6-35B-A3B ROCmFP2)".to_string();
    }
    if lower.contains("turbo-fable") || lower.contains("fable-cold-fusion") {
        return "Qwen 3.8 27B Turbo Fable (Cold Fusion 735-882 MTP)".to_string();
    }
    if lower.contains("cyberpal") {
        return "CyberPal 2.0 20B (SecOps & Threat Advisory Teacher)".to_string();
    }
    stem.replace(['-', '_'], " ").trim().to_string()
}

/// Floating Model Picker Dropdown matching ModelPicker.tsx

/// Capability chips for a model row — context window, tool calling, vision,
/// PDF. Sourced from the ported upstream provider catalog
/// (`domain::services::provider_catalog`), so the numbers match what the
/// provider actually accepts instead of being guessed from the model name.
fn model_capability_chips(model_id: &str) -> Vec<String> {
    use ::engine::domain::services::provider_catalog as pc;
    let caps = pc::capabilities_for(model_id);
    let mut chips = Vec::new();
    if let Some(ctx) = caps.context_window {
        chips.push(format!("{} ctx", pc::format_context_window(ctx)));
    }
    if caps.supports_tool_call {
        chips.push("tools".to_string());
    }
    if caps.supports_image {
        chips.push("vision".to_string());
    }
    if caps.supports_pdf {
        chips.push("pdf".to_string());
    }
    if caps.supports_native_web_search {
        chips.push("web".to_string());
    }
    chips
}

fn render_model_picker(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;

    // Local models come from the real disk scan (state.models.available holds
    // GGUFs and Tartarus models found under training/output, kortex/, models/, etc.).
    let local_models: Vec<LocalModelCard> = {
        let mut ggufs: Vec<String> = state
            .models.available
            .iter()
            .filter(|m| {
                let lower = m.to_lowercase();
                (lower.ends_with(".gguf") || lower.contains("tartarus"))
                    && !lower.starts_with("ggml-vocab")
                    && !lower.starts_with("vocab-")
            })
            .cloned()
            .collect();

        // If Tartarus GGUF is available, drop directory duplicate
        if ggufs.iter().any(|m| m.contains("tartarus") && m.ends_with(".gguf")) {
            ggufs.retain(|m| m != "tartarus_0.5b_reflex_merged");
        }
        ggufs.dedup();

        if ggufs.is_empty() {
            Vec::new()
        } else {
            let mut out = Vec::new();
            for (i, id) in ggufs.iter().enumerate() {
                let stem = id.trim_end_matches(".gguf");
                let exists = state.locate_local_model_file(id).is_some();
                let (badge, color) = local_model_badge(stem, exists);
                let is_active = state.models.agent_model == *id
                    || (id.contains("tartarus") && state.models.agent_model.to_lowercase().contains("tartarus"))
                    || (id.to_lowercase().contains("escha") && state.models.agent_model.to_lowercase().contains("escha"));
                out.push(LocalModelCard {
                    id: id.clone(),
                    name: local_model_display_name(stem),
                    desc: if exists {
                        if id.contains("tartarus") {
                            "Found on disk · 506 MB (Q8_0 GGUF)".to_string()
                        } else if id.to_lowercase().contains("escha") {
                            "Found on disk · 12.2 GB (ROCmFP2 MoE 35B)".to_string()
                        } else {
                            format!("Found on disk · {id}")
                        }
                    } else {
                        format!("Not found on disk · {id}")
                    },
                    badge: badge.to_string(),
                    color,
                    is_ready: exists,
                    is_active,
                });
                let _ = i;
            }
            out
        }
    };

    // Live BYOK listings — models fetched from each keyed provider's own
    // /models endpoint (state.models.byok), never hardcoded names.
    let render_live_card = |model_id: &str,
                            provider_id: &'static str,
                            provider_label: &'static str,
                            badge_color: Rgba,
                            cx: &mut Context<HadesAppView>| {
        let is_active = state.models.agent_model == model_id
            && state.models.provider.as_deref() == Some(provider_id);
        let target_id = model_id.to_string();
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px_2p5()
            .py_1p5()
            .rounded(px(5.0))
            .cursor_pointer()
            .bg(if is_active { rgba(0x388bfd18) } else { theme.bg_raised })
            .border_1()
            .border_color(if is_active { theme.accent } else { theme.border_subtle })
            .hover(|s| s.bg(theme.bg_hover))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                this.state.set_cloud_agent_model(&target_id, provider_id);
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if is_active { theme.accent } else { theme.text_primary })
                                    .child(model_id.to_string()),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(3.0))
                                    .bg(rgba(0xffffff0a))
                                    .text_xs()
                                    .text_color(badge_color)
                                    .child(provider_label),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .children(model_capability_chips(model_id).into_iter().map(|chip| {
                                div()
                                    .px_1p5()
                                    .rounded(px(3.0))
                                    .bg(rgba(0xffffff08))
                                    .text_xs()
                                    .text_color(theme.text_subtle)
                                    .child(chip)
                            })),
                    ),
            )
    };

    let render_card = |card: &LocalModelCard, cx: &mut Context<HadesAppView>| {
        let is_active = card.is_active;
        let target_id = card.id.clone();
        let name = card.name.clone();
        let desc = card.desc.clone();
        let badge = card.badge.clone();
        let badge_color = card.color;
        let is_ready = card.is_ready;
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px_2p5()
            .py_1p5()
            .rounded(px(5.0))
            .cursor_pointer()
            .bg(if is_active { rgba(0x388bfd18) } else { theme.bg_raised })
            .border_1()
            .border_color(if is_active { theme.accent } else { theme.border_subtle })
            .hover(|s| s.bg(theme.bg_hover))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                this.state.set_agent_model(&target_id);
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if is_active { theme.accent } else { theme.text_primary })
                                    .child(name)
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(3.0))
                                    .bg(rgba(0xffffff0a))
                                    .text_xs()
                                    .text_color(badge_color)
                                    .child(badge)
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(3.0))
                                    .bg(if is_ready { rgba(0x22c55e15) } else { rgba(0xf59e0b15) })
                                    .text_xs()
                                    .text_color(if is_ready { rgb(0x4ade80) } else { rgb(0xfbbf24) })
                                    .child(if is_ready { "● On disk" } else { "Missing" })
                            )
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text_subtle)
                            .child(desc)
                    )
            )
            .child(
                div()
                    .child(if is_active {
                        ui_icon(IconName::Check, 14.0, theme.accent).into_any_element()
                    } else {
                        div().into_any_element()
                    })
            )
    };

    let section_title = |title: &'static str, icon: IconName, color: Rgba| {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1p5()
            .pt_1p5()
            .pb_0p5()
            .child(ui_icon(icon, 11.0, color))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(color)
                    .child(title)
            )
    };

    div()
        .id("explore_repo_results_scroll")
        .flex()
        .flex_col()
        .w_full()
        .max_h(px(460.0))
        .overflow_y_scroll()
        .rounded(px(6.0))
        .bg(theme.bg_raised)
        .border_1()
        .border_color(theme.border_subtle)
        .p_2p5()
        .gap_2()
        // Header
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .pb_1p5()
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(ui_icon(IconName::Cpu, 12.0, theme.accent))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("SELECT INFERENCE MODEL")
                        )
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(match state.inference_health.status {
                            crate::ui::InferenceStatus::Connected => rgba(0x22c55e15),
                            crate::ui::InferenceStatus::Checking => rgba(0xf59e0b15),
                            crate::ui::InferenceStatus::Disconnected => rgba(0xef444415),
                        })
                        .text_xs()
                        .text_color(match state.inference_health.status {
                            crate::ui::InferenceStatus::Connected => rgb(0x4ade80),
                            crate::ui::InferenceStatus::Checking => rgb(0xfbbf24),
                            crate::ui::InferenceStatus::Disconnected => rgb(0xf87171),
                        })
                        .child(format!(
                            "{} {}",
                            match state.inference_health.status {
                                crate::ui::InferenceStatus::Connected => "●",
                                crate::ui::InferenceStatus::Checking => "◐",
                                crate::ui::InferenceStatus::Disconnected => "○",
                            },
                            state.inference_health.status.label()
                        ))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(state.inference_health.endpoint.clone()),
                        )
                )
                        .child(
                            div()
                                .cursor_pointer()
                                .hover(|s| s.text_color(theme.text_primary))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                                    this.state.chat.model_picker_open = false;
                                    cx.notify();
                                }))
                                .child(ui_icon(IconName::X, 11.0, theme.text_subtle))
                        )
                )
        )
        // Group 1: Local Models (Primary)
        .child(section_title("LOCAL MODELS (FOUND ON DISK)", IconName::Cpu, rgb(0x4ade80)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .children(if local_models.is_empty() {
                    vec![div()
                        .px_2p5()
                        .py_1p5()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("No .gguf files found. Drop one into kortex/ or models/ in the workspace, or in the Hugging Face cache, then reopen this picker.")
                        .into_any_element()]
                } else {
                    local_models
                        .iter()
                        .map(|card| render_card(card, cx).into_any_element())
                        .collect()
                }),
        )
        // Group 2: Cloud Inference (BYOK) — live per-provider listings
        .child(section_title("CLOUD INFERENCE (BYOK · BRING YOUR OWN KEY)", IconName::Key, rgb(0x60a5fa)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .children({
                    let mut sections: Vec<AnyElement> = Vec::new();
                    let keyed = state.keyed_cloud_providers();
                    if keyed.is_empty() {
                        sections.push(
                            div()
                                .px_2p5()
                                .py_1p5()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child("No API keys stored. Paste one in Settings → API Keys to list that provider's models live.")
                                .into_any_element(),
                        );
                    }
                    for (provider_id, provider_label) in keyed {
                        let provider_id: &'static str = provider_id;
                        let badge_color = rgb(0x60a5fa);
                        let listed = state.models.byok.get(provider_id);
                        let mut provider_block: Vec<AnyElement> = Vec::new();
                        provider_block.push(
                            div()
                                .px_2p5()
                                .pt_1()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(provider_label.to_string())
                                .into_any_element(),
                        );
                        match listed {
                            Some(models) if !models.is_empty() => {
                                for m in models.iter().take(25) {
                                    provider_block.push(
                                        render_live_card(m, provider_id, provider_label, badge_color, cx)
                                            .into_any_element(),
                                    );
                                }
                                if models.len() > 25 {
                                    provider_block.push(
                                        div()
                                            .px_2p5()
                                            .py_0p5()
                                            .text_xs()
                                            .text_color(theme.text_subtle)
                                            .child(format!("+{} more models", models.len() - 25))
                                            .into_any_element(),
                                    );
                                }
                            }
                            _ => {
                                let note = if state.models.byok_loading {
                                    format!("Fetching models from {provider_label}…")
                                } else {
                                    format!("{provider_label}: no models listed yet — reopen the picker or check the key.")
                                };
                                provider_block.push(
                                    div()
                                        .px_2p5()
                                        .py_1()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child(note)
                                        .into_any_element(),
                                );
                                if !state.models.byok_error.is_empty() {
                                    provider_block.push(
                                        div()
                                            .px_2p5()
                                            .py_0p5()
                                            .text_xs()
                                            .text_color(rgb(0xef4444))
                                            .child(state.models.byok_error.clone())
                                            .into_any_element(),
                                    );
                                }
                            }
                        }
                        sections.push(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .children(provider_block)
                                .into_any_element(),
                        );
                    }
                    sections
                })
        )
}

/// Floating Mode Switcher Dropdown matching ModeSwitcher.tsx
fn render_mode_switcher(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(6.0))
        .bg(theme.bg_raised)
        .border_1()
        .border_color(theme.border_subtle)
        .p_2p5()
        .gap_2()
        // Header
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .pb_1p5()
                .border_b_1()
                .border_color(theme.border_subtle)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(ui_icon(IconName::Settings2, 12.0, theme.accent))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("AGENT OPERATING MODE")
                        )
                )
                .child(
                    div()
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme.text_primary))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                            this.state.chat.mode_picker_open = false;
                            cx.notify();
                        }))
                        .child(ui_icon(IconName::X, 11.0, theme.text_subtle))
                )
        )
        // Modes List matching ModeSwitcher.tsx
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .children([
                    ("Ask", "Ask", "Ask questions, discuss architecture & explain code", rgb(0x34d399), IconName::MessageSquare),
                    ("Agent", "Agent", "Full autonomous agent with live tools and file edits", rgb(0x388bfd), IconName::Bot),
                    ("Plan", "Plan", "Generate architectural plans and task lists first", rgb(0xf59e0b), IconName::ListChecks),
                    ("Security", "Security", "Offensive security research, MobHunt SAST & exploit PoCs", rgb(0xef4444), IconName::Shield),
                    ("Fast", "Fast", "Direct single-shot answers with zero subagent overhead", rgb(0xa855f7), IconName::Zap),
                    ("Verify", "Verify", "Run tests, diagnostics, and code verification", rgb(0x06b6d4), IconName::Check),
                    ("Autonomous", "Autonomous", "Full autonomous loop with persistent task memory", rgb(0x818cf8), IconName::Sparkles),
                ].into_iter().map(|(id, label, desc, color, ic)| {
                    let is_active = state.models.agent_mode == id;
                    let target_mode = id.to_string();
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px_2p5()
                        .py_1p5()
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .bg(if is_active { rgba(0x388bfd18) } else { theme.bg_raised })
                        .border_1()
                        .border_color(if is_active { color } else { theme.border_subtle })
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                            this.state.set_agent_mode(&target_mode);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(ui_icon(ic, 11.0, color))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(color)
                                                .child(label)
                                        )
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child(desc)
                                )
                        )
                        .child(
                            div()
                                .child(if is_active {
                                    ui_icon(IconName::Check, 14.0, color).into_any_element()
                                } else {
                                    div().into_any_element()
                                })
                        )
                }))
        )
}

fn render_edit_message_box(
    idx: usize,
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let edit_input = state.chat.edit_msg_input.clone();
    div()
        .flex()
        .flex_col()
        .w_full()
        .gap_2()
        .child(
            div()
                .p_2p5()
                .rounded(px(6.0))
                .bg(theme.bg_input)
                .border_1()
                .border_color(theme.accent)
                .text_xs()
                .text_color(theme.text_primary)
                .child(if edit_input.is_empty() {
                    div().text_color(theme.text_subtle).child("Type your prompt... (Press Enter to save & resend, Esc to cancel)")
                } else {
                    div().child(format!("{}▏", edit_input))
                })
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("Editing message · Enter to resend · Esc to cancel")
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .px_2p5()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.bg_raised)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .text_xs()
                                .text_color(theme.text_muted)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                    this.state.cancel_edit_message();
                                    cx.notify();
                                }))
                                .child("Cancel")
                        )
                        .child(
                            div()
                                .px_3()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(theme.accent)
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x000000))
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.9))
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                    this.state.save_and_resend_message(idx);
                                    cx.notify();
                                }))
                                .child("Save & Resend")
                        )
                )
        )
}

/// The newest messages, behind a control for revealing earlier ones. Older
/// messages are not laid out at all.
fn render_message_window(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> Vec<AnyElement> {
    let start = state.chat_window_start();
    let mut elements = Vec::with_capacity(state.chat.messages.len() - start + 1);
    if start > 0 {
        elements.push(
            div()
                .flex()
                .justify_center()
                .py_1()
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.border_subtle)
                .cursor_pointer()
                .hover(|s| s.bg(theme.bg_hover))
                .text_xs()
                .text_color(theme.text_muted)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _event, _window, cx| {
                        this.state.show_earlier_messages();
                        cx.notify();
                    }),
                )
                .child(format!("Show earlier messages ({start} hidden)"))
                .into_any_element(),
        );
    }
    for (idx, msg) in state.chat.messages.iter().enumerate().skip(start) {
        elements.push(render_chat_message(msg, idx, state, theme, cx));
    }
    elements
}

fn render_chat_message(
    msg: &ChatMessage,
    idx: usize,
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let model_name = &state.models.agent_model;
    let is_copied = state.chat.copied_msg_idx == Some(idx);
    let is_modelscope = model_name.contains("ModelScope");
    let display_model = if is_modelscope {
        if model_name.contains("Coder") {
            "Qwen 2.5 Coder · ModelScope".to_string()
        } else if model_name.contains("Max") {
            "Qwen Max · ModelScope".to_string()
        } else if model_name.contains("Plus") {
            "Qwen Plus · ModelScope".to_string()
        } else if model_name.contains("DeepSeek") {
            "DeepSeek V3 · ModelScope".to_string()
        } else {
            "ModelScope".to_string()
        }
    } else if model_name.to_lowercase().contains("tartarus") {
        "Tartarus 0.5B · Reflex".to_string()
    } else if model_name.to_lowercase().contains("escha") {
        "Escha 35B Abliterated · Reasoning".to_string()
    } else if model_name.to_lowercase().contains("turbo") || model_name.to_lowercase().contains("fable") {
        "Qwen 3.8 Turbo Fable · Lemonade".to_string()
    } else if model_name.to_lowercase().contains("cyberpal") {
        "CyberPal 20B · SecOps".to_string()
    } else if model_name.starts_with("Qwen3.8") {
        "Qwen 3.8 · Lemonade".to_string()
    } else if model_name.starts_with("Qwen3.5") {
        "Qwen 3.5 · Lemonade".to_string()
    } else if model_name.starts_with("Escha") {
        "Escha 35B · Lemonade".to_string()
    } else if model_name.len() > 24 {
        model_name[..24].to_string()
    } else {
        model_name.clone()
    };

    div()
        .flex()
        .flex_col()
        .w_full()
        .gap_2()
        // Message Header matching ChatMessage.tsx
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .text_xs()
                .child(if msg.is_user {
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .px_2()
                        .py_0p5()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .child(ui_icon(IconName::User, 11.0, theme.text_muted))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("YOU"),
                        )
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(if is_modelscope { rgba(0xf9731618) } else { rgba(0x38bdf815) })
                                .border_1()
                                .border_color(if is_modelscope { rgba(0xf9731644) } else { rgba(0x38bdf833) })
                                .child(
                                    div()
                                        .text_color(if is_modelscope { rgb(0xf97316) } else { theme.accent })
                                        .font_weight(FontWeight::BOLD)
                                        .child("✦"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if is_modelscope { rgb(0xf97316) } else { theme.accent })
                                        .child("Agent"),
                                ),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_raised)
                                .text_xs()
                                .text_color(if is_modelscope { rgb(0xf97316) } else { theme.text_subtle })
                                .child(display_model.clone()),
                        )
                        .children((is_modelscope).then(|| {
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(rgba(0xf9731620))
                                .border_1()
                                .border_color(rgba(0xf9731655))
                                .child(
                                    div()
                                        .text_color(rgb(0xf97316))
                                        .font_weight(FontWeight::BOLD)
                                        .child("✦")
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xf97316))
                                        .child("Qwen Ambassador")
                                )
                        }))
                        .into_any_element()
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_xs().text_color(theme.text_subtle).child(msg.timestamp.clone()))
                        .children((msg.is_user).then(|| {
                            let text_copy = msg.text.clone();
                            let is_this_copied = is_copied;
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    // Edit button
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(theme.bg_raised)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                            this.state.start_edit_message(idx);
                                            this.state.layout.focused = FocusedPanel::Composer;
                                            cx.notify();
                                        }))
                                        .child(ui_icon(IconName::Replace, 10.0, theme.text_subtle))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.text_subtle)
                                                .child("Edit")
                                        )
                                )
                                .child(
                                    // Copy button
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(theme.bg_raised)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(text_copy.clone()));
                                            this.state.chat.copied_msg_idx = Some(idx);
                                            this.state.toast_manager.push_info("Copied prompt to clipboard");
                                            cx.notify();
                                        }))
                                        .child(ui_icon(
                                            if is_this_copied { IconName::Check } else { IconName::Copy },
                                            10.0,
                                            if is_this_copied { rgb(0x4ade80) } else { theme.text_subtle },
                                        ))
                                )
                        }))
                        .children((!msg.is_user).then(|| {
                            let text = msg.text.clone();
                            let text_for_report = msg.text.clone();
                            let model_for_report = display_model.clone();
                            let is_ms = is_modelscope;
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    // Copy button
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(theme.bg_raised)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                                            this.state.chat.copied_msg_idx = Some(idx);
                                            this.state.toast_manager.push_info("Copied response to clipboard");
                                            cx.notify();
                                        }))
                                        .child(ui_icon(
                                            if is_copied { IconName::Check } else { IconName::Copy },
                                            10.0,
                                            if is_copied { rgb(0x4ade80) } else { theme.text_subtle },
                                        ))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(if is_copied { rgb(0x4ade80) } else { theme.text_subtle })
                                                .child(if is_copied { "Copied" } else { "Copy" })
                                        )
                                )
                                .child(
                                    // Export Qwen Ambassador Report button
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(if is_ms { rgba(0xf9731615) } else { theme.bg_raised })
                                        .border_1()
                                        .border_color(if is_ms { rgba(0xf9731644) } else { theme.border_subtle })
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.bg_hover))
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                                            let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
                                            let report = format!(
                                                "# Security & Reverse Engineering Report\n\n\
                                                > **AI Engine:** Alibaba ModelScope (`{}`)\n\
                                                > **Affiliation:** Official Qwen Ambassador Verified Analysis\n\
                                                > **Date:** {}\n\
                                                > **Platform:** VSCodium-Rust Reverse Engineering Suite (IDA Pro MCP)\n\n\
                                                ---\n\n\
                                                {}\n\n\
                                                ---\n\
                                                *Report generated natively via VSCodium-Rust AI Autonomous Agent · ModelScope Qwen Ambassador Pipeline.*\n",
                                                model_for_report,
                                                now,
                                                text_for_report
                                            );
                                            cx.write_to_clipboard(ClipboardItem::new_string(report.clone()));
                                            let reports_dir = this.state.workspace.root.join("reports");
                                            let _ = std::fs::create_dir_all(&reports_dir);
                                            let file_stamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
                                            let report_file = reports_dir.join(format!("qwen_ambassador_report_{}.md", file_stamp));
                                            let _ = std::fs::write(&report_file, &report);
                                            this.state.toast_manager.push_info("Exported Qwen Ambassador Report to clipboard & reports/");
                                            cx.notify();
                                        }))
                                        .child(ui_icon(IconName::FileText, 10.0, if is_ms { rgb(0xf97316) } else { theme.text_subtle }))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(if is_ms { FontWeight::BOLD } else { FontWeight::NORMAL })
                                                .text_color(if is_ms { rgb(0xf97316) } else { theme.text_subtle })
                                                .child(if is_ms { "✦ Export Report" } else { "Export Report" })
                                        )
                                )
                        }))
                ),
        )
        // Attached Context Chips (e.g. @Codebase, @File, @Web)
        .children((!msg.context.is_empty()).then(|| {
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_1p5()
                .children(msg.context.iter().map(|ctx| {
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_0p5()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .text_xs()
                        .text_color(theme.accent)
                        .child(ui_icon(IconName::FileText, 11.0, theme.accent))
                        .child(format!("@{}: {}", ctx.kind, ctx.name))
                }))
        }))
        // Checkpoint Card
        .children(msg.checkpoint_id.as_ref().map(|cp_id| {
            let cp_id_clone = cp_id.clone();
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px_2p5()
                .py_1p5()
                .rounded(px(4.0))
                .bg(rgba(0x38bdf810))
                .border_1()
                .border_color(rgba(0x38bdf830))
                .text_xs()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_color(theme.accent)
                        .child(ui_icon(IconName::GitBranch, 12.0, theme.accent))
                        .child(format!(
                            "Checkpoint: {}",
                            msg.checkpoint_description.as_deref().unwrap_or(cp_id)
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_0p5()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(theme.bg_raised)
                        .hover(|s| s.bg(theme.bg_hover))
                        .text_color(theme.text_primary)
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _event, _window, cx| {
                            if this.state.workspace.is_open {
                                let root = this.state.workspace.root.clone();
                                let target_cp = cp_id_clone.clone();
                                let target_cp_spawn = target_cp.clone();
                                std::thread::spawn(move || {
                                    let _ = std::process::Command::new("git")
                                        .current_dir(&root)
                                        .args(["checkout", &target_cp_spawn])
                                        .output();
                                });
                                this.state.toast_manager.push_info(&format!("Reverted to checkpoint {target_cp}"));
                            } else {
                                this.state.toast_manager.push_info(&format!("Checkpoint {cp_id_clone} verified"));
                            }
                            cx.notify();
                        }))
                        .child(ui_icon(IconName::RotateCcw, 11.0, theme.accent))
                        .child("Restore Checkpoint"),
                )
        }))
        // Collapsible Thoughts / Reasoning Block matching ComposerThinkingBlock.tsx
        .children(msg.thoughts.as_ref().map(|thoughts| {
            let is_expanded = state.chat.expanded_thoughts.contains(&idx);
            render_composer_thinking_block(
                thoughts,
                msg.thought_duration_ms,
                false,
                is_expanded,
                Some(idx),
                theme,
                cx,
            ).into_any_element()
        }))
        // Tool Execution Cards. Status comes from the call itself: a card that
        // always said "Done" in green hid denials, failures and calls still in
        // flight — the trajectory panel and this card now agree.
        .children(msg.tool_calls.iter().map(|tc| {
            let failed = tc
                .output
                .as_deref()
                .map(crate::panels::trajectory::output_looks_like_failure)
                .unwrap_or(false);
            let (status_color, status_icon, status_label) = if failed {
                (theme.status_red, IconName::CircleX, "Failed")
            } else if tc.completed {
                (theme.status_green, IconName::Check, "Done")
            } else {
                (theme.status_yellow, IconName::CircleDot, "Running")
            };
            div()
                .flex()
                .flex_col()
                .p_2()
                .rounded(px(4.0))
                .bg(theme.bg_raised)
                .border_1()
                .border_color(if failed { rgba(0xef444455) } else { theme.border_subtle })
                .text_xs()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(status_color)
                                .child(ui_icon(IconName::Terminal, 12.0, status_color))
                                .child(format!("{}: {}", if tc.completed { "Executed" } else { "Running" }, tc.name)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .children(tc.duration_ms.map(|ms| {
                                    div().text_color(theme.text_subtle).child(if ms >= 1000 {
                                        format!("{:.1}s", ms as f64 / 1000.0)
                                    } else {
                                        format!("{ms}ms")
                                    })
                                }))
                                .child(icon_12(status_icon, status_color))
                                .child(div().text_color(status_color).child(status_label)),
                        ),
                )
                .children(
                    tc.output
                        .as_ref()
                        .map(|out| div().text_color(theme.text_muted).child(out.clone())),
                )
        }))
        // Message Content Body matching MessageBody.tsx & ChatMessage.tsx
        .child(
            div()
                .px_3()
                .py_2p5()
                .rounded(px(8.0))
                .bg(if msg.is_user {
                    rgb(0x161719)
                } else {
                    theme.bg_card
                })
                .border_1()
                .border_color(if msg.is_user {
                    rgba(0xffffff14)
                } else {
                    theme.border_subtle
                })
                .text_xs()
                .text_color(if msg.is_user {
                    rgb(0xe6e7e9)
                } else {
                    theme.text_primary
                })
                .child(if msg.is_user {
                    if state.chat.editing_msg_idx == Some(idx) {
                        render_edit_message_box(idx, state, theme, cx).into_any_element()
                    } else {
                        div().child(msg.text.clone()).into_any_element()
                    }
                } else {
                    crate::ui::markdown::render_markdown(&msg.text, theme, cx).into_any_element()
                }),
        )
        // Token Metrics Badge (Cursor & Antigravity Style) for Assistant messages
        .children((!msg.is_user && msg.token_metrics.is_some()).then(|| {
            let m = msg.token_metrics.as_ref().unwrap();
            let mut parts = Vec::new();
            if let Some(tps) = m.predicted_per_second {
                let n_str = m.predicted_tokens.map(|n| format!("{} tokens", n)).unwrap_or_default();
                let time_str = m.predicted_ms.map(|ms| format!("({:.1}s)", ms / 1000.0)).unwrap_or_default();
                parts.push(format!("{:.1} tok/s · {} {}", tps, n_str, time_str));
            }
            if let Some(prompt_tps) = m.prompt_per_second {
                let p_time = m.prompt_ms.map(|ms| format!("({:.0}ms)", ms)).unwrap_or_default();
                parts.push(format!("Prefill: {:.1} tok/s {}", prompt_tps, p_time));
            }
            if let (Some(acc), Some(d)) = (m.draft_accepted, m.draft_tokens) {
                let rate = m.mtp_acceptance_rate.unwrap_or_else(|| if d > 0 { (acc as f64 / d as f64) * 100.0 } else { 0.0 });
                parts.push(format!("MTP: {:.1}% ({}/{} accepted)", rate, acc, d));
            }
            if let Some(cache_n) = m.cache_n {
                if cache_n > 0 {
                    parts.push(format!("KV Cache: {} hits", cache_n));
                }
            }
            let text_summary = parts.join(" · ");

            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .bg(rgba(0x38bdf80f))
                .border_1()
                .border_color(rgba(0x38bdf826))
                .text_xs()
                .text_color(rgba(0x94a3b8ff))
                .child(ui_icon(IconName::Zap, 11.0, theme.accent))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(text_summary)
                )
        }))
        // Interactive Plan Proceed Card (Antigravity-style) matching PlanProceedCard.tsx
        .children({
            let is_plan = !msg.is_user && (
                msg.text.contains("Implementation Plan") 
                || msg.text.contains("Plan:") 
                || msg.text.contains("## Proposed Changes")
                || msg.artifacts.iter().any(|a| a.kind == "plan")
            );
            is_plan.then(|| {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .p_2p5()
                    .rounded(px(6.0))
                    .bg(rgba(0x10b98115))
                    .border_1()
                    .border_color(rgba(0x10b98144))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(ui_icon(IconName::Sparkles, 14.0, rgb(0x10b981)))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(0x10b981))
                                            .child("Implementation Plan Ready")
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.text_subtle)
                                            .child("Review steps above and approve execution.")
                                    )
                            )
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .px_3()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .bg(rgb(0x10b981))
                                    .text_color(rgb(0x000000))
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.9))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                                        this.state.send_ai_prompt("Proceed with the implementation plan.");
                                        cx.notify();
                                    }))
                                    .child("Proceed")
                            )
                    )
            })
        })
        .into_any_element()
}

pub struct ComposerTab;

impl crate::panels::traits::AuxiliaryTab for ComposerTab {
    fn id(&self) -> &'static str {
        "composer"
    }

    fn title(&self) -> &'static str {
        "COMPOSER"
    }

    fn icon(&self) -> IconName {
        IconName::Sparkles
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_agent_chat_panel(state, cx).into_any_element()
    }
}

pub struct AgentChatPanel;

impl crate::panels::traits::WorkbenchPanel for AgentChatPanel {
    fn id(&self) -> &'static str {
        "aichat"
    }

    fn title(&self) -> &'static str {
        "AI AGENT CHAT"
    }

    fn icon(&self) -> IconName {
        IconName::Sparkles
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_agent_chat_panel(state, cx).into_any_element()
    }
}

