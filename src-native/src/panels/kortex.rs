use crate::app_state::HadesNativeState;
use crate::panels::traits::AuxiliaryTab;
use crate::ui::icons::{icon_12, ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub struct KortexPanel;

impl AuxiliaryTab for KortexPanel {
    fn id(&self) -> &'static str {
        "kortex"
    }

    fn title(&self) -> &'static str {
        "Kortex"
    }

    fn icon(&self) -> IconName {
        IconName::Layers
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_kortex_panel(state, cx).into_any_element()
    }
}

pub fn render_kortex_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;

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
                                .child(ui_icon(IconName::Cpu, 14.0, theme.accent))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_primary)
                                        .child("KORTEX AIM SERVICES")
                                )
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_raised)
                                .text_xs()
                                .text_color(if state.inference.server_running {
                                    theme.status_green
                                } else {
                                    theme.text_subtle
                                })
                                .child(if state.inference.server_running {
                                    "Daemon Running"
                                } else {
                                    "Daemon Stopped"
                                })
                        )
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("Semantic memory, vector retrieval, and prompt KV-cache accelerator")
                )
        )
        // Codebase Indexing Catalog Summary Card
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
                                .child("WORKSPACE VECTOR CATALOG")
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.accent)
                                .font_weight(FontWeight::MEDIUM)
                                .child(::engine::domain::indexing::embeddings::default_embed_model())
                        )
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .p_2()
                                .rounded(px(5.0))
                                .bg(theme.bg_raised)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child("Indexed Chunks")
                                )
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.accent)
                                        .child(format!("{}", state.inference.chunks_indexed))
                                )
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .p_2()
                                .rounded(px(5.0))
                                .bg(theme.bg_raised)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.text_subtle)
                                        .child("Index Status")
                                )
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.status_green)
                                        .child(state.inference.indexing_status.clone())
                                )
                        )
                )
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
                                .bg(theme.accent)
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.9))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _event, _window, cx| {
                                    this.state.toggle_kortex_server();
                                    cx.notify();
                                }))
                                .child(icon_12(IconName::Power, theme.text_on_accent))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme.text_on_accent)
                                        .child(if state.inference.server_running {
                                            "Stop Kortex Server"
                                        } else {
                                            "Start Kortex Server"
                                        })
                                )
                        )
                )
        )
        // Kortex server status
        .child(
            div()
                .id("kortex_panel_scroll")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .p_3()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted)
                        .child("KORTEX SERVER")
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .p_2p5()
                        .rounded(px(6.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .gap_1p5()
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
                                        .child(
                                            div()
                                                .w(px(7.0))
                                                .h(px(7.0))
                                                .rounded_full()
                                                .bg(if state.inference.server_running {
                                                    theme.status_green
                                                } else {
                                                    theme.text_subtle
                                                })
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child("Kortex Inference Server")
                                        )
                                )
                                .child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(theme.bg_input)
                                        .text_xs()
                                        .font_family("Consolas")
                                        .text_color(theme.text_muted)
                                        .child("127.0.0.1:8001")
                                )
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .child(if state.inference.server_running {
                                    "llama-server is reachable on port 8001 and serving the selected Kortex model."
                                } else {
                                    "llama-server is not running. Use Start Kortex Server to launch it."
                                })
                        )
                )
                // Tartarus Pure Rust Tiered MoE Accelerator Card
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted)
                        .child("TARTARUS TIERED MoE ACCELERATOR (PURE RUST)")
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .p_3()
                        .rounded(px(6.0))
                        .bg(theme.bg_surface)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .gap_2()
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
                                        .child(ui_icon(IconName::Zap, 13.0, theme.accent))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child("Tartarus Pure Rust Core")
                                        )
                                )
                                .child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(3.0))
                                        .bg(theme.bg_raised)
                                        .text_xs()
                                        .font_family("Consolas")
                                        .text_color(theme.status_green)
                                        .child("ROCm / HIP (GFX1201)")
                                )
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_subtle)
                                .line_height(relative(1.3))
                                .child("Zero C++/CUDA lock-in. Reference architecture built from scratch in pure Rust for AMD RX 9060 XT, Apple Metal, and multi-threaded CPU.")
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .p_2()
                                        .rounded(px(4.0))
                                        .bg(theme.bg_raised)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.text_subtle)
                                                .child("Target Model")
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child("Qwen3.6-35B-Escha")
                                        )
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .p_2()
                                        .rounded(px(4.0))
                                        .bg(theme.bg_raised)
                                        .border_1()
                                        .border_color(theme.border_subtle)
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.text_subtle)
                                                .child("Reflex Drafter")
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.accent)
                                                .child("Qwen2.5-Coder-0.5B")
                                        )
                                )
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .pt_1()
                                .border_t_1()
                                .border_color(theme.border_subtle)
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .justify_between()
                                        .text_xs()
                                        .child(
                                            div().text_color(theme.text_subtle).child("Memory Hierarchy:")
                                        )
                                        .child(
                                            div().font_weight(FontWeight::MEDIUM).text_color(theme.text_muted).child("Tier 0 VRAM | Tier 1 RAM | Tier 2 NVMe")
                                        )
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .justify_between()
                                        .text_xs()
                                        .child(
                                            div().text_color(theme.text_subtle).child("Slot Partitioning:")
                                        )
                                        .child(
                                            div().font_weight(FontWeight::MEDIUM).text_color(theme.status_green).child("Equitable Per-Layer Quotas (q = slots / L)")
                                        )
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .justify_between()
                                        .text_xs()
                                        .child(
                                            div().text_color(theme.text_subtle).child("Speculative Decoding:")
                                        )
                                        .child(
                                            div().font_weight(FontWeight::BOLD).text_color(theme.accent).child("2.4x – 3.2x tokens/sec")
                                        )
                                )
                        )
                )
                .child(
                    div()
                        .text_xs()
                        .line_height(relative(1.4))
                        .text_color(theme.text_subtle)
                        .child("Workspace vector indexing is active; memory tiers and streaming prefetch are governed strictly by Tartarus.")
                )
        )
}
