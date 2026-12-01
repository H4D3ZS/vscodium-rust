// Rendering for the local AI wizard (modal overlay) and its Settings card.

use super::local_ai::{fmt_bytes, fmt_gb, LocalAiState, Phase, Shared};
use crate::app_state::HadesNativeState;
use crate::theme::Theme;
use crate::ui::components::progress_bar;
use crate::HadesAppView;
use gpui_kit::gpui::*;
use vscode_rust_app::domain::ai::local_runtime::{
    backend::RuntimeBackend, catalog::ModelEntry, hardware::HardwareProfile, manager, recipe::RuntimePlan,
};

/// Headroom for the llama.cpp archive and temp files beyond the model bytes.
const RUNTIME_MARGIN: u64 = 600 << 20;

fn button(
    label: &str,
    primary: bool,
    theme: &Theme,
    on_click: impl Fn(&mut HadesAppView, &mut Context<HadesAppView>) + 'static,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    div()
        .px_3()
        .py_1p5()
        .rounded(px(5.0))
        .cursor_pointer()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .bg(if primary { theme.accent } else { theme.bg_titlebar })
        .text_color(if primary { theme.text_on_accent } else { theme.text_primary })
        .border_1()
        .border_color(if primary { theme.accent } else { theme.border_subtle })
        .hover(|s| s.bg(if primary { theme.accent_hover } else { theme.bg_hover }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| {
                on_click(this, cx);
                cx.notify();
            }),
        )
        .child(label.to_string())
        .into_any_element()
}

fn line(text: impl Into<SharedString>, color: Rgba) -> Div {
    div().text_xs().text_color(color).child(text.into())
}

fn hardware_lines(hw: &HardwareProfile, plan: &RuntimePlan, budget_mb: u64, theme: &Theme) -> Div {
    let gpu = match hw.gpus.first() {
        Some(g) if g.unified => format!("{} (shares system memory)", g.name),
        Some(g) if g.vram_mb > 0 => format!("{} ({} VRAM)", g.name, fmt_gb(g.vram_mb)),
        Some(g) => g.name.clone(),
        None => "none detected (CPU only)".to_string(),
    };
    let mut col = div().flex().flex_col().gap_1();
    // AMD first: the NPU, then the Radeon.
    if let Some(n) = &hw.npu {
        col = col.child(line(format!("Ryzen AI NPU: {} ({})", n.name, n.family), theme.text_primary));
    }
    col.child(line(format!("GPU: {gpu}"), theme.text_primary))
        .child(line(
            format!("Memory: {} total, {} free; usable for the model: {}", fmt_gb(hw.total_ram_mb), fmt_gb(hw.free_ram_mb), fmt_gb(budget_mb)),
            theme.text_primary,
        ))
        .child(line(format!("Recommended recipe: {}", plan.primary().label()), theme.text_primary))
        .child(line(plan.reason.clone(), theme.text_muted))
}

fn model_row(m: &ModelEntry, fits: bool, selected: bool, theme: &Theme, cx: &mut Context<HadesAppView>) -> AnyElement {
    let id = m.id.clone();
    div()
        .flex()
        .flex_row()
        .justify_between()
        .px_2()
        .py_1()
        .rounded(px(4.0))
        .cursor_pointer()
        .bg(if selected { theme.bg_active } else { theme.bg_raised })
        .hover(|s| s.bg(theme.bg_hover))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| {
                this.state.local_ai.selected = Some(id.clone());
                cx.notify();
            }),
        )
        .child(line(m.name.clone(), if fits { theme.text_primary } else { theme.text_subtle }))
        .child(line(
            format!("{}{}", fmt_bytes(m.size_mb << 20), if fits { "" } else { "  (too large)" }),
            theme.text_muted,
        ))
        .into_any_element()
}

/// Bytes to fetch: the runtime (if missing) plus the chat and embedding models.
fn download_bytes(s: &Shared, plan: &RuntimePlan, chat: &ModelEntry, be: &dyn RuntimeBackend) -> u64 {
    let embed = s.catalog.embedding(plan, &|m| be.can_serve(m)).map_or(0, |e| e.size_mb << 20);
    s.runtime.as_ref().map_or(0, |r| r.bytes) + (chat.size_mb << 20) + embed
}

fn choose_body(state: &HadesNativeState, s: &Shared, cx: &mut Context<HadesAppView>) -> AnyElement {
    let theme = &state.theme;
    let (Some(hw), Some(plan), Some(be)) = (s.hw.as_ref(), s.plan.as_ref(), manager::backend_by_id(&s.backend_id)) else {
        return line("Detecting hardware...", theme.text_muted).into_any_element();
    };
    let la = &state.local_ai;
    let prop = manager::propose(be.as_ref(), hw, &s.catalog, plan, la.selected.as_deref());
    let mut col = div().flex().flex_col().gap_3().child(hardware_lines(hw, plan, hw.model_budget_mb(), theme));
    let Some(m) = prop.model.clone() else {
        return col
            .child(line("This machine has too little memory for the bundled models.", theme.text_muted))
            .child(button("Not now", false, theme, |t, _| t.state.local_ai.dismiss(), cx))
            .into_any_element();
    };
    let need = download_bytes(s, plan, &m, be.as_ref()) + RUNTIME_MARGIN;
    let disk_ok = s.free_disk.map_or(true, |f| f >= need);
    let runtime = match &s.runtime {
        Some(r) => format!("{} will be downloaded from {} ({}).", r.what, r.source, fmt_bytes(r.bytes)),
        None => format!("{} is already installed.", be.label()),
    };
    col = col
        .child(line(
            format!("Model: {} ({}, {}k context)", m.name, fmt_bytes(m.size_mb << 20), prop.context / 1024),
            theme.text_primary,
        ))
        .child(line(runtime, theme.text_primary))
        .child(line(
            format!(
                "Total download about {}, {} free on disk{}. Nothing is downloaded until you click.",
                fmt_bytes(need),
                s.free_disk.map_or("unknown".to_string(), fmt_bytes),
                if disk_ok { "" } else { ": not enough space" }
            ),
            if disk_ok { theme.text_muted } else { theme.accent },
        ));
    if la.advanced {
        let switch = format!("Runtime: {} (click to switch)", be.label());
        col = col.child(button(&switch, false, theme, |t, _| t.state.local_ai.toggle_backend(), cx));
        let rows = prop.choices.iter().map(|(e, fits)| model_row(e, *fits, e.id == m.id, theme, cx));
        col = col.child(div().flex().flex_col().gap_1().children(rows));
    }
    let adv_label = if la.advanced { "Hide options" } else { "Advanced" };
    col.child(
        div()
            .flex()
            .flex_row()
            .gap_2()
            .child(button("Download and start", true, theme, move |t, _| t.state.local_ai.install_and_start(), cx))
            .child(button(adv_label, false, theme, |t, _| t.state.local_ai.advanced ^= true, cx))
            .child(button("Not now", false, theme, |t, _| t.state.local_ai.dismiss(), cx)),
    )
    .into_any_element()
}

fn running_body(state: &HadesNativeState, s: &Shared, cx: &mut Context<HadesAppView>) -> AnyElement {
    let theme = &state.theme;
    let ai = manager::active();
    let url = ai.as_ref().map(|a| a.chat.base_url()).unwrap_or_default();
    let reply = if s.testing {
        "Waiting for the model...".to_string()
    } else {
        s.reply.clone().unwrap_or_default()
    };
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(line(format!("Running at {url}"), theme.text_primary))
        .child(line("Works offline from now on. It also starts automatically at launch.", theme.text_muted))
        .child(line(reply, theme.text_primary))
        .child(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(button("Test chat", true, theme, |t, _| t.state.local_ai.test_chat(), cx))
                .child(button("Switch model", false, theme, |t, _| {
                    t.state.local_ai.stop_and_disable();
                    t.state.local_ai.advanced = true;
                }, cx))
                .child(button("Stop and disable", false, theme, |t, _| t.state.local_ai.stop_and_disable(), cx))
                .child(button("Done", false, theme, |t, _| t.state.local_ai.open = false, cx)),
        )
        .into_any_element()
}

fn progress_body(state: &HadesNativeState, s: &Shared, cx: &mut Context<HadesAppView>) -> AnyElement {
    let theme = &state.theme;
    let frac = state.local_ai.progress_fraction();
    let what = if s.verifying { "Verifying" } else { "Downloading" };
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(line(format!("{what} {}", s.stage), theme.text_primary))
        .child(progress_bar(frac, theme.accent, theme))
        .child(line(format!("{} of {}", fmt_bytes(s.done), fmt_bytes(s.total)), theme.text_muted))
        .child(button("Cancel", false, theme, |t, _| t.state.local_ai.cancel_download(), cx))
        .into_any_element()
}

/// The first-run / change-model wizard, or `None` while closed.
pub fn render_overlay(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> Option<AnyElement> {
    let la: &LocalAiState = &state.local_ai;
    if !la.open {
        return None;
    }
    let theme = &state.theme;
    let s = la.lock();
    let body = match &s.phase {
        Phase::Idle | Phase::Detecting => line("Detecting hardware...", theme.text_muted).into_any_element(),
        Phase::Choose => choose_body(state, &s, cx),
        Phase::Installing => progress_body(state, &s, cx),
        Phase::Starting => line("Starting the model...", theme.text_muted).into_any_element(),
        Phase::Running => running_body(state, &s, cx),
        Phase::Failed(e) => div()
            .flex()
            .flex_col()
            .gap_2()
            .child(line(e.clone(), theme.accent))
            .child(button("Try again", true, theme, |t, _| t.state.local_ai.install_and_start(), cx))
            .into_any_element(),
    };
    drop(s);
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(rgba(0x000000aa))
            .flex()
            .justify_center()
            .items_center()
            .child(
                div()
                    .w(px(560.0))
                    .max_w_full()
                    .p_5()
                    .gap_3()
                    .flex()
                    .flex_col()
                    .bg(theme.bg_raised)
                    .border_1()
                    .border_color(theme.border_focus)
                    .rounded(px(8.0))
                    .shadow_lg()
                    .child(div().text_base().font_weight(FontWeight::BOLD).text_color(theme.text_primary).child("Set up local AI"))
                    .child(line(
                        "Runs on this computer: no account, no subscription, and offline after the download.",
                        theme.text_muted,
                    ))
                    .child(body),
            )
            .into_any_element(),
    )
}

/// Settings > AI Models > Local AI.
pub fn render_settings_card(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
    let theme = &state.theme;
    let status = match manager::active() {
        Some(a) => format!("Running {} at {}", a.model_id, a.chat.base_url()),
        None => "Not running".to_string(),
    };
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_3()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(theme.text_primary).child("Built-in local AI"))
        .child(line(status, theme.text_muted))
        .child(line(
            "Hardware-matched GGUF model served by llama.cpp on 127.0.0.1. Used when no other backend is configured.",
            theme.text_muted,
        ))
        .child(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .child(button("Set up or change model", true, theme, |t, _| t.state.local_ai.open_wizard(), cx))
                .child(button("Stop and disable", false, theme, |t, _| t.state.local_ai.stop_and_disable(), cx)),
        )
        .into_any_element()
}
