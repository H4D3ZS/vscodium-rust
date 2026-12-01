//! Rendering for the ACP additions to the agent chat panel: the agent picker,
//! plan checklist, permission prompts and diffs.

use crate::app_state::HadesNativeState;
use crate::panels::acp_chat::DiffView;
use crate::ui::icons::{ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;
use vscode_rust_app::domain::acp::registry::resolve_binary;
use vscode_rust_app::domain::acp::{PermissionPrompt, PlanItem};

const MAX_DIFF_LINES: usize = 12;

/// Picker row plus whatever the active ACP turn is showing. Renders nothing
/// extra for the built-in agent beyond the picker row.
pub fn render_acp_strip(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let (plan, permissions, diffs) = match state.acp.live.lock() {
        Ok(l) => (l.plan.clone(), l.permissions.clone(), l.diffs.clone()),
        Err(_) => Default::default(),
    };
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .px_2p5()
        .pt_2()
        .child(render_picker(state, cx))
        .children((!plan.is_empty()).then(|| render_plan(&plan, state).into_any_element()))
        .children(permissions.iter().map(|p| render_permission(p, state, cx).into_any_element()))
        .children(diffs.iter().rev().take(3).map(|d| render_diff(d, state).into_any_element()))
}

fn chip(label: String, active: bool, state: &HadesNativeState) -> Div {
    let theme = &state.theme;
    div()
        .flex()
        .items_center()
        .gap_1()
        .px_2()
        .py_0p5()
        .rounded(px(4.0))
        .cursor_pointer()
        .text_xs()
        .bg(if active { theme.accent.opacity(0.15) } else { theme.bg_card })
        .border_1()
        .border_color(if active { theme.accent.opacity(0.5) } else { theme.border_subtle })
        .text_color(if active { theme.accent } else { theme.text_muted })
        .hover(|s| s.bg(theme.bg_hover))
        .child(label)
}

fn render_picker(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let theme = &state.theme;
    let current = state.acp.selected.as_ref().map_or("Built-in (local)".to_string(), |a| a.name.clone());
    let mut col = div().flex().flex_col().gap_1().child(
        chip(format!("Agent: {current}"), state.acp.is_active(), state)
            .id("acp_picker_toggle")
            .child(ui_icon(IconName::ChevronDown, 11.0, theme.text_subtle))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _e, _w, cx| {
                    this.state.acp.toggle_picker();
                    cx.notify();
                }),
            ),
    );
    if state.acp.picker_open {
        let builtin = chip("Built-in (local)".into(), !state.acp.is_active(), state)
            .id("acp_pick_builtin")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _e, _w, cx| {
                    this.state.acp.select(None);
                    cx.notify();
                }),
            );
        col = col.child(builtin);
        for (i, spec) in state.acp.agents.iter().enumerate() {
            let installed = resolve_binary(spec).is_ok();
            let label = if installed { spec.name.clone() } else { format!("{} (not installed)", spec.name) };
            let active = state.acp.selected.as_ref().is_some_and(|s| s.id == spec.id);
            let spec = spec.clone();
            let row = chip(label, active, state).id(("acp_pick", i)).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _e, _w, cx| {
                    match resolve_binary(&spec) {
                        Ok(_) => this.state.acp.select(Some(spec.clone())),
                        Err(e) => this.state.toast_manager.push_error(&e.to_string()),
                    }
                    cx.notify();
                }),
            );
            col = col.child(row);
        }
    }
    col
}

fn render_plan(plan: &[PlanItem], state: &HadesNativeState) -> impl IntoElement {
    let theme = &state.theme;
    div()
        .flex()
        .flex_col()
        .gap_0p5()
        .p_2()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(theme.text_subtle).child("PLAN"))
        .children(plan.iter().map(|item| {
            let (mark, color) = match item.status.as_str() {
                "completed" => ("[x]", theme.status_green),
                "in_progress" => ("[~]", theme.accent),
                _ => ("[ ]", theme.text_muted),
            };
            div().text_xs().text_color(color).child(format!("{mark} {}", item.content))
        }))
}

fn button(label: &str, allow: bool, state: &HadesNativeState) -> Div {
    let theme = &state.theme;
    let color = if allow { theme.status_green } else { theme.status_red };
    div()
        .px_3()
        .py_0p5()
        .rounded(px(4.0))
        .cursor_pointer()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .bg(color.opacity(0.15))
        .border_1()
        .border_color(color.opacity(0.4))
        .text_color(color)
        .hover(|s| s.bg(color.opacity(0.28)))
        .child(label.to_string())
}

fn render_permission(p: &PermissionPrompt, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let theme = &state.theme;
    let buttons = p.options.iter().enumerate().map(|(i, opt)| {
        let (id, option) = (p.id, opt.id.clone());
        button(&opt.name, opt.allow, state).id(("acp_perm", (p.id as usize) * 16 + i)).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| {
                this.state.acp.resolve_permission(id, Some(option.clone()));
                cx.notify();
            }),
        )
    });
    let deny_id = p.id;
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .p_2()
        .rounded(px(6.0))
        .bg(theme.status_yellow.opacity(0.1))
        .border_1()
        .border_color(theme.status_yellow.opacity(0.5))
        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(theme.text_primary).child(p.title.clone()))
        .child(div().flex().flex_row().flex_wrap().gap_1p5().children(buttons).child(
            button("Dismiss", false, state).id(("acp_perm_dismiss", deny_id as usize)).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _e, _w, cx| {
                    this.state.acp.resolve_permission(deny_id, None);
                    cx.notify();
                }),
            ),
        ))
}

fn render_diff(d: &DiffView, state: &HadesNativeState) -> impl IntoElement {
    let theme = &state.theme;
    let removed = d.old.iter().flat_map(|o| o.lines()).take(MAX_DIFF_LINES).map(|l| (format!("- {l}"), theme.status_red));
    let added = d.new.lines().take(MAX_DIFF_LINES).map(|l| (format!("+ {l}"), theme.status_green));
    div()
        .flex()
        .flex_col()
        .p_2()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(theme.text_primary).child(d.path.display().to_string()))
        .children(removed.chain(added).map(|(line, color)| div().text_xs().text_color(color).child(line)))
}
