mod composer;

use crate::app_state::{ChatMessage, FocusedPanel, HadesNativeState};
use crate::ui::icons::{icon_12, ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::gpui::*;
use gpui_kit::prelude::FluentBuilder;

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
    let (_, width) = state.layout.effective_widths(state.layout.last_window_w);
    let panel = composer::PanelLayout::new(width);
    let show_messages = !state.chat.model_picker_open
        && !state.chat.mode_picker_open
        && !state.chat.context_picker_open;
    let empty_conversation = show_messages && state.chat.messages.is_empty() && !state.chat.thinking;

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
                .min_h(px(0.0))
                .px(px(panel.gutter))
                .py_2()
                .gap_3()
                .children(state.chat.model_picker_open.then(|| render_model_picker(state, cx)))
                .children(state.chat.mode_picker_open.then(|| render_mode_switcher(state, cx)))
                .children(state.chat.context_picker_open.then(|| composer::render_context_picker(state, cx)))
                .children(empty_conversation.then(|| render_fresh_agent_view(state)))
                .children((show_messages && !state.chat.messages.is_empty()).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .children(render_message_window(state, theme, cx))
                        .into_any_element()
                }))
                .children((show_messages && state.chat.thinking).then(|| render_live_response(state, cx)))
                .overflow_y_scrollbar(),
        )
        // Composer
        .child(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .px(px(panel.gutter))
                .pb_1p5()
                .bg(theme.bg_sidebar)
                .gap_1()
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
                            .trim_start_matches('@')
                            .to_lowercase();
                        let matching_files: Vec<_> = state
                            .workspace.tree
                            .iter()
                            .filter(|f| {
                                !f.is_dir
                                    && (query.is_empty()
                                        || f.name.to_lowercase().contains(&query))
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
                                            .flex_1()
                                            .min_w_0()
                                            .child(icon_12(IconName::FileCode, theme.accent))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.text_primary)
                                                    .truncate()
                                                    .child(name),
                                            ),
                                    )
                                    .child(
                                        div().min_w_0().max_w(relative(0.45)).truncate().text_xs().text_color(theme.text_subtle).child(path),
                                    )
                            }))
                    }),
                )
                .children(crate::panels::proposals::render_review_link(state, cx))
                .child(composer::render_input(state, panel, cx))
                .child(composer::render_footer(state, panel, cx)),
        )
}

fn render_live_response(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let text = state.current_streaming_text();
    let advanced = state.settings.advanced_mode;
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .text_xs()
                .text_color(theme.text_muted)
                .child(ui_icon(IconName::Sparkles, 12.0, theme.accent))
                .child(if text.is_empty() {
                    "Working…"
                } else {
                    "Responding…"
                })
                .children(advanced.then(|| {
                    let (tokens, tps, elapsed, mtp) = state.current_live_metrics();
                    let mut label = format!("{tokens} tokens · {elapsed:.1}s");
                    if tps > 0.0 {
                        label.push_str(&format!(" · {tps:.1} tok/s"));
                    }
                    if let Some(rate) = mtp {
                        label.push_str(&format!(" · MTP {rate:.0}%"));
                    }
                    div().text_color(theme.text_subtle).child(label)
                })),
        )
        .children(
            advanced
                .then(|| state.current_streaming_thoughts())
                .and_then(|thoughts| {
                    (!thoughts.trim().is_empty()).then(|| {
                        render_composer_thinking_block(
                            &thoughts,
                            None,
                            true,
                            state.chat.live_thought_expanded,
                            None,
                            theme,
                            cx,
                        )
                    })
                }),
        )
        .children((!text.is_empty()).then(|| {
            div()
                .text_sm()
                .text_color(theme.text_primary)
                .child(crate::ui::markdown::render_markdown_live(&text, theme, cx))
        }))
}

fn render_fresh_agent_view(state: &HadesNativeState) -> impl IntoElement {
    let theme = &state.theme;
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(104.0))
        .items_center()
        .justify_center()
        .gap_2()
        .px_2()
        .text_center()
        .child(gpui_kit::gpui::img(crate::ui::icons::get_app_icon()).size(px(40.0)))
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child("Start a conversation"),
        )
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

/// A model found by disk discovery or reported by the local backend.
struct LocalModelCard {
    id: String,
    name: String,
    desc: String,
    badge: String,
    color: Rgba,
    from_disk: bool,
    is_active: bool,
}

/// Classify a local model by what its filename actually says. Anything
/// unrecognised is labelled generically instead of being given a fake tier.
fn local_model_badge(stem: &str) -> (&'static str, Rgba) {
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

    let active_id = state.models.agent_model.to_ascii_lowercase();
    let mut seen = std::collections::HashSet::new();
    let mut local_models: Vec<_> = state.models.available.iter().filter_map(|id| {
        let lower = id.to_ascii_lowercase();
        let is_tartarus = lower.contains("tartarus");
        if !(lower.ends_with(".gguf") || is_tartarus)
            || lower.starts_with("ggml-vocab")
            || lower.starts_with("vocab-")
            || !seen.insert(id)
        {
            return None;
        }
        let stem = id.trim_end_matches(".gguf");
        let (badge, color) = local_model_badge(stem);
        Some(LocalModelCard {
            id: id.clone(),
            name: local_model_display_name(stem),
            desc: id.clone(),
            badge: badge.to_string(),
            color,
            from_disk: state.models.disk_models.contains(id),
            is_active: active_id == lower
                || (is_tartarus && active_id.contains("tartarus"))
                || (lower.contains("escha") && active_id.contains("escha")),
        })
    }).collect();
    if local_models.iter().any(|card| card.id.contains("tartarus") && card.id.ends_with(".gguf")) {
        local_models.retain(|card| card.id != "tartarus_0.5b_reflex_merged");
    }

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
            .min_w_0()
            .gap_1p5()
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
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .flex_wrap()
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .truncate()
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
                            .flex_wrap()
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
        let from_disk = card.from_disk;
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .min_w_0()
            .gap_1p5()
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
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .flex_wrap()
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .truncate()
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
                                    .bg(if from_disk { rgba(0x22c55e15) } else { rgba(0xf59e0b15) })
                                    .text_xs()
                                    .text_color(if from_disk { rgb(0x4ade80) } else { rgb(0xfbbf24) })
                                    .child(if from_disk { "On disk" } else { "Server" })
                            )
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text_subtle)
                            .min_w_0()
                            .truncate()
                            .child(desc)
                    )
            )
            .child(
                div()
                    .flex_shrink_0()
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
        .id("agent-model-picker")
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
                .gap_1()
                .flex_wrap()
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
                                .child("Choose a model")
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
        .child(section_title("Local models", IconName::Cpu, rgb(0x4ade80)))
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
        .child(section_title("Cloud models", IconName::Key, rgb(0x60a5fa)))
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
                                .child("Add a key in Settings → API Keys to see cloud models.")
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
                    (::engine::domain::ai::engine::types::SOURCE_REVIEW_MODE, "Source Review", "Read-only local review of selected workspace source", rgb(0x34d399), IconName::Shield),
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
    let has_text = !msg.text.trim().is_empty();
    let advanced = state.settings.advanced_mode;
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
    } else {
        model_name.chars().take(24).collect()
    };

    div()
        .flex()
        .flex_col()
        .w_full()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .text_xs()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted)
                        .children((!msg.is_user).then(|| {
                            ui_icon(IconName::Sparkles, 12.0, theme.accent)
                        }))
                        .child(if msg.is_user { "You" } else { "Agent" }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .children(advanced.then(|| {
                            div().text_color(theme.text_subtle).child(msg.timestamp.clone())
                        }))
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
                        .children((!msg.is_user && has_text).then(|| {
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
                                .children((advanced || is_ms).then(|| {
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
                                                .child("Export report")
                                        )
                                }))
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
        .children(msg.thoughts.as_ref().filter(|_| advanced).map(|thoughts| {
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
        .children(msg.tool_calls.iter().filter_map(|tc| {
            let failed = tc.output.as_deref().is_some_and(
                crate::panels::trajectory::output_looks_like_failure,
            );
            if !advanced {
                return failed.then(|| {
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_xs()
                        .text_color(theme.status_red)
                        .child(icon_12(IconName::CircleX, theme.status_red))
                        .child(format!("{} failed", tc.name))
                });
            }
            let (status_color, status_icon, status_label) = if failed {
                (theme.status_red, IconName::CircleX, "Failed")
            } else if tc.completed {
                (theme.status_green, IconName::Check, "Done")
            } else {
                (theme.status_yellow, IconName::CircleDot, "Running")
            };
            Some(div()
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
                ))
        }))
        // Message text
        .child(
            div()
                .when(msg.is_user, |el| {
                    el.px_3()
                        .py_2()
                        .rounded(px(8.0))
                        .bg(theme.bg_composer)
                })
                .text_sm()
                .text_color(theme.text_primary)
                .child(if msg.is_user {
                    if state.chat.editing_msg_idx == Some(idx) {
                        render_edit_message_box(idx, state, theme, cx).into_any_element()
                    } else {
                        div().child(msg.text.clone()).into_any_element()
                    }
                } else if has_text {
                    crate::ui::markdown::render_markdown(&msg.text, theme, cx).into_any_element()
                } else {
                    div().text_color(theme.text_muted).child("No reply text.").into_any_element()
                }),
        )
        // Generation metrics
        .children(msg.token_metrics.as_ref().filter(|_| advanced && !msg.is_user).map(|m| {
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
            let is_plan = !msg.is_user
                && !state.chat.thinking
                && idx + 1 == state.chat.messages.len()
                && matches!(state.models.agent_mode.as_str(), "Plan" | "Planning")
                && msg.artifacts.iter().any(|a| a.kind == "plan");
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

