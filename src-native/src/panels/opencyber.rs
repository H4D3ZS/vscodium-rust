//! Apex "OPENCYBER" tab: engagement, scope, approval, container and evidence.

use super::apex::{get_apex_state, ApexSubTab};
use super::hunting_model::HuntAction;
use super::opencyber_model::{self as model, Action, EngagementView, Snapshot};
use crate::app_state::HadesNativeState;
use crate::theme::Theme;
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::sync::{Mutex, MutexGuard, OnceLock};
use ::engine::domain::security::opencyber::{docker, engagement};

#[derive(Default)]
struct PanelState {
    busy: bool,
    snapshot: Option<Snapshot>,
    error: String,
}

fn panel() -> MutexGuard<'static, PanelState> {
    static STATE: OnceLock<Mutex<PanelState>> = OnceLock::new();
    STATE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

fn dispatch(view: &mut HadesAppView, action: Action, cx: &mut Context<HadesAppView>) {
    if !view.state.workspace.is_open {
        panel().error = "Open a folder first: engagements are per workspace.".into();
        cx.notify();
        return;
    }
    if std::mem::replace(&mut panel().busy, true) {
        return;
    }
    let workspace = view.state.workspace.root.clone();
    let engine = view.state.ensure_services().state.ai.engine.clone();
    cx.notify();
    cx.spawn(async move |this, cx| {
        let result = cx
            .background_executor()
            .spawn(async move { model::run(engine, workspace, action) })
            .await;
        {
            let mut state = panel();
            state.busy = false;
            match result {
                Ok(snapshot) => {
                    state.error.clear();
                    state.snapshot = Some(snapshot);
                }
                Err(e) => state.error = e,
            }
        }
        let refresh = HuntAction::Refresh;
        let _ = this.update(cx, |view, cx| {
            super::hunting::dispatch(view, refresh, cx);
            cx.notify();
        });
    })
    .detach();
}

fn button(
    label: &'static str,
    action: Action,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    div()
        .px_2()
        .py_0p5()
        .rounded(px(4.0))
        .cursor_pointer()
        .border_1()
        .border_color(theme.border_subtle)
        .bg(theme.bg_raised)
        .text_color(theme.text_primary)
        .text_xs()
        .hover(|s| s.bg(theme.bg_hover))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| dispatch(this, action.clone(), cx)),
        )
        .child(label)
        .into_any_element()
}

/// Sub-tab button that also loads fresh data when opened.
pub fn tab_button(active: ApexSubTab, theme: &Theme, cx: &mut Context<HadesAppView>) -> AnyElement {
    let selected = active == ApexSubTab::OpenCyber;
    div()
        .px_2()
        .py_0p5()
        .rounded(px(4.0))
        .cursor_pointer()
        .bg(if selected {
            theme.bg_raised
        } else {
            theme.bg_sidebar
        })
        .text_color(if selected {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .text_xs()
        .font_weight(if selected {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        })
        .hover(|s| s.bg(theme.bg_hover))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                if let Ok(mut apex) = get_apex_state().lock() {
                    apex.active_tab = ApexSubTab::OpenCyber;
                }
                dispatch(this, Action::Refresh, cx);
            }),
        )
        .child("OPENCYBER")
        .into_any_element()
}

pub(super) fn card(title: &str, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .p_2()
        .rounded(px(6.0))
        .border_1()
        .border_color(theme.border_subtle)
        .bg(theme.bg_card)
        .text_xs()
        .text_color(theme.text_primary)
        .child(div().font_weight(FontWeight::BOLD).child(title.to_string()))
}

pub(super) fn muted(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div().text_color(theme.text_muted).child(text.into())
}

pub(super) fn row() -> Div {
    div().flex().flex_row().flex_wrap().gap_1()
}

fn container_card(snap: &Snapshot, theme: &Theme, cx: &mut Context<HadesAppView>) -> Div {
    let server = match (snap.enabled, snap.connected) {
        (_, true) => "MCP server: session started (Reconnect after restarting the container)",
        (true, false) => "MCP server: enabled, NOT connected",
        (false, false) => "MCP server: disabled",
    };
    let connect = if snap.enabled { "Reconnect" } else { "Enable" };
    let mut buttons = row().child(button(connect, Action::SetEnabled(true), theme, cx));
    if snap.enabled {
        buttons = buttons.child(button("Disable", Action::SetEnabled(false), theme, cx));
    }
    card("CONTAINER", theme)
        .child(snap.docker.label())
        .child(muted(snap.docker.remediation(), theme))
        .child(muted(docker::PLATFORM_NOTE, theme))
        .child(server)
        .child(buttons)
}

fn scope_list(title: &str, entries: &[String], theme: &Theme) -> Div {
    let body = if entries.is_empty() {
        "(none)".to_string()
    } else {
        entries.join("\n")
    };
    div()
        .flex()
        .flex_col()
        .child(muted(title.to_string(), theme))
        .child(body)
}

fn approval_row(view: &EngagementView, theme: &Theme, cx: &mut Context<HadesAppView>) -> Div {
    let status = |text: &'static str| div().child(text);
    if !view.authorized {
        return status("Blocked: set `authorized = true` once you hold written authorization.")
            .text_color(theme.status_red);
    }
    let (text, color, label, action) = if view.approved {
        let text = "Approved: the agent may test the in-scope targets.";
        (text, theme.status_green, "Revoke", Action::Revoke)
    } else {
        let text = "Review the scope above, then approve it for this session.";
        let approve = Action::Approve(view.digest.clone());
        (
            text,
            theme.status_red,
            "I am authorized: approve this scope",
            approve,
        )
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(status(text).text_color(color))
        .child(row().child(button(label, action, theme, cx)))
}

fn engagement_card(snap: &Snapshot, theme: &Theme, cx: &mut Context<HadesAppView>) -> Div {
    let base = card("ENGAGEMENT", theme).child(muted(engagement::ENGAGEMENT_FILE, theme));
    match &snap.engagement {
        Err(why) => base
            .child(div().text_color(theme.status_red).child(why.clone()))
            .child(row().child(button("Create template", Action::CreateTemplate, theme, cx))),
        Ok(view) => {
            let id = if view.id.is_empty() {
                "(not created yet)"
            } else {
                &view.id
            };
            base.child(view.program.clone())
                .child(muted(format!("id: {id}"), theme))
                .child(scope_list("In scope", &view.in_scope, theme))
                .child(scope_list("Out of scope", &view.out_of_scope, theme))
                .child(approval_row(view, theme, cx))
        }
    }
}

fn evidence_card(snap: &Snapshot, theme: &Theme) -> Div {
    let base = card("RECENT EVIDENCE", theme).child(muted(
        ".opencyber/evidence/<engagement>/evidence.jsonl",
        theme,
    ));
    if snap.evidence.is_empty() {
        return base.child(muted("No tool calls recorded yet.", theme));
    }
    base.children(snap.evidence.iter().map(|line| div().child(line.clone())))
}

pub fn render_tab(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
    let theme = &state.theme;
    let (busy, error, snapshot) = {
        let p = panel();
        (p.busy, p.error.clone(), p.snapshot.clone())
    };
    let mut body = div().flex().flex_col().gap_2().child(
        row()
            .items_center()
            .child(button("Refresh", Action::Refresh, theme, cx))
            .child(muted(if busy { "Working…" } else { "" }, theme).text_xs()),
    );
    if !error.is_empty() {
        body = body.child(div().text_xs().text_color(theme.status_red).child(error));
    }
    // A snapshot of another folder must never be shown (or approved) here.
    match snapshot.filter(|s| s.workspace == state.workspace.root) {
        Some(snap) => {
            if !snap.message.is_empty() {
                body = body.child(div().text_xs().child(snap.message.clone()));
            }
            body.child(engagement_card(&snap, theme, cx))
                .child(container_card(&snap, theme, cx))
                .child(evidence_card(&snap, theme))
                .child(super::hunting::section(state, cx))
        }
        None => body.child(muted("Press Refresh to load this workspace.", theme).text_xs()),
    }
    .into_any_element()
}
