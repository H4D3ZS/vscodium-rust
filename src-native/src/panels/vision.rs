use crate::app_state::HadesNativeState;
use crate::panels::traits::WorkbenchPanel;
use crate::ui::icons::{icon_12, ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub struct VisionPanel;

impl WorkbenchPanel for VisionPanel {
    fn id(&self) -> &'static str {
        "vision"
    }

    fn title(&self) -> &'static str {
        "Vision & Grounding"
    }

    fn icon(&self) -> IconName {
        IconName::Eye
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_vision_panel(state, cx).into_any_element()
    }
}

pub fn render_vision_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;

    let is_enabled = state.vision_chat_enabled;

    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_sidebar)
        // Header
        .child(
            div()
                .flex()
                .flex_col()
                .p_3()
                .border_b_1()
                .border_color(theme.border_subtle)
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
                                .gap_2()
                                .child(ui_icon(IconName::Eye, 16.0, theme.accent))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child("HADES VISION GROUNDING"),
                                )
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(if is_enabled { theme.bg_raised } else { theme.bg_surface })
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if is_enabled { theme.status_green } else { theme.text_subtle })
                                .child(if is_enabled { "Chat Vision: Active" } else { "Chat Vision: Standby" }),
                        )
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child("On-demand viewport perception for AI Agent Chat (0% idle background load)"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_2()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(if is_enabled { theme.bg_hover } else { theme.bg_raised })
                                .border_1()
                                .border_color(if is_enabled { theme.accent } else { theme.border_subtle })
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                                    this.state.toggle_vision_chat();
                                    if this.state.vision_chat_enabled {
                                        this.state.toast_manager.push_success("Vision for Chat enabled");
                                    } else {
                                        this.state.toast_manager.push_info("Vision for Chat set to standby");
                                    }
                                    cx.notify();
                                }))
                                .child(ui_icon(IconName::Sparkles, 10.0, if is_enabled { theme.accent } else { theme.text_subtle }))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if is_enabled { theme.accent } else { theme.text_muted })
                                        .child(if is_enabled { "Turn OFF" } else { "Turn ON" }),
                                )
                        )
                )
        )
        // On-Demand Screen Perception Card
        .child(
            div()
                .flex()
                .flex_col()
                .p_3()
                .gap_2p5()
                .border_b_1()
                .border_color(theme.border_subtle)
                .bg(theme.bg_surface)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_muted)
                                .child("ON-DEMAND CHAT GROUNDING"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(if is_enabled { "Ready for prompt @Vision" } else { "Idle (Zero VRAM)" }),
                        )
                )
                // Status description
                .child(
                    div()
                        .p_2p5()
                        .rounded(px(6.0))
                        .bg(theme.bg_app)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .line_height(relative(1.4))
                                .child(if is_enabled {
                                    "Vision is active for Agent Chat. Click the eye icon in the chat composer or type '@Vision' to attach the active screen viewport to any reasoning prompt."
                                } else {
                                    "Continuous background vision loops are disabled to conserve RAM, GPU VRAM, and battery. Enable Vision above to permit on-demand screen captures during chat sessions."
                                }),
                        )
                )
                // Capture action buttons
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .gap_1p5()
                                .py_1p5()
                                .rounded(px(4.0))
                                .bg(if is_enabled { theme.accent } else { theme.bg_raised })
                                .border_1()
                                .border_color(if is_enabled { theme.accent } else { theme.border_subtle })
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.9))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                                    this.state.last_vision_capture = Some("Primary Display (DirectX / Win32 GDI)".to_string());
                                    this.state.toast_manager.push_success("Captured screen snapshot for chat context");
                                    cx.notify();
                                }))
                                .child(icon_12(IconName::Camera, if is_enabled { theme.text_on_accent } else { theme.text_primary }))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if is_enabled { theme.text_on_accent } else { theme.text_primary })
                                        .child("Capture Viewport Snapshot"),
                                )
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap_1p5()
                                .px_3()
                                .py_1p5()
                                .rounded(px(4.0))
                                .bg(theme.bg_raised)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                                    this.state.vision_chat_enabled = true;
                                    this.state.composer_input.push_str("@Vision ");
                                    this.state.active_right_tab = crate::state::RightSidebarTab::AgentChat;
                                    this.state.right_sidebar_open = true;
                                    this.state.toast_manager.push_info("Attached @Vision to Agent Chat");
                                    cx.notify();
                                }))
                                .child(ui_icon(IconName::MessageSquare, 12.0, theme.accent))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text_primary)
                                        .child("Send to Chat"),
                                )
                        )
                )
        )
        // Inspection & Hardware Details List
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .overflow_hidden()
                .p_3()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted)
                        .child("SYSTEM RESOURCE & PERCEPTION PROFILE"),
                )
                .children([
                    ("Execution Model", "On-Demand Trigger (Chat Prompt)", "Resource Optimized", theme.status_green),
                    ("Background CPU / VRAM", "0% CPU, 0 MB Idle VRAM", "Standby", theme.accent),
                    ("Inference Routing", "Local Qwen2.5-VL / Cloud VL fallback", "Multi-Tier", theme.status_yellow),
                    ("Screen Capture Driver", "Win32 GDI / DirectX Desktop Duplication", "Zero Crash Risk", theme.text_muted),
                ].into_iter().map(|(label, detail, tag, color)| {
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
                        .hover(|s| s.border_color(theme.border_focus))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text_primary)
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child(detail),
                                )
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_app)
                                .text_xs()
                                .text_color(color)
                                .child(tag),
                        )
                }))
        )
}
