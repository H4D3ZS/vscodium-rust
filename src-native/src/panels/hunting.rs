//! "Hunting" section under the OpenCyber tab: engagement scope, each harness
//! (status, toggle, tier cap), the approval queue and recent evidence.

use super::hunting_model::{
    self as model, HarnessRow, HuntAction, HuntSnapshot, QueuedCall, ScopeView,
};
use super::opencyber::{card, muted, row};
use crate::app_state::HadesNativeState;
use crate::theme::Theme;
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::sync::{Mutex, MutexGuard, OnceLock};

#[derive(Default)]
struct PanelState {
    busy: bool,
    snapshot: Option<HuntSnapshot>,
    error: String,
}

fn panel() -> MutexGuard<'static, PanelState> {
    static STATE: OnceLock<Mutex<PanelState>> = OnceLock::new();
    STATE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

/// Reloads the section for the open folder. Called by the OpenCyber tab's own
/// refresh hook, so the two stay in step.
pub fn dispatch(view: &mut HadesAppView, action: HuntAction, cx: &mut Context<HadesAppView>) {
    if !view.state.workspace.is_open || std::mem::replace(&mut panel().busy, true) {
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
        let _ = this.update(cx, |_, cx| cx.notify());
    })
    .detach();
}

fn button(
    label: &'static str,
    action: HuntAction,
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

fn scope_card(scope: &Result<ScopeView, String>, theme: &Theme) -> Div {
    let base =
        card("HUNTING SCOPE", theme).child(muted("One engagement file for every harness", theme));
    match scope {
        Err(why) => base.child(div().text_color(theme.status_red).child(why.clone())),
        Ok(s) => {
            let (text, color) = match s.approved {
                true => ("approved for this session", theme.status_green),
                false => (
                    "NOT approved: every harness call is refused",
                    theme.status_red,
                ),
            };
            let list = |title: &str, items: &[String]| {
                let body = if items.is_empty() {
                    "(none)".to_string()
                } else {
                    items.join(", ")
                };
                div().child(muted(format!("{title}: "), theme)).child(body)
            };
            base.child(format!("{} (cap: {})", s.program, s.max_tier))
                .child(div().text_color(color).child(text))
                .child(list("In scope", &s.in_scope))
                .child(list("Out of scope (wins)", &s.out_of_scope))
        }
    }
}

fn harness_row(h: &HarnessRow, theme: &Theme, cx: &mut Context<HadesAppView>) -> Div {
    let toggle = if h.enabled {
        ("Disable", false)
    } else {
        ("Enable", true)
    };
    let mut buttons = row().child(button(
        toggle.0,
        HuntAction::Toggle(h.id.clone(), toggle.1),
        theme,
        cx,
    ));
    if h.breaker_open {
        buttons = buttons.child(button(
            "Reset breaker",
            HuntAction::ResetBreaker(h.id.clone()),
            theme,
            cx,
        ));
    }
    let mut out = div()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(div().font_weight(FontWeight::BOLD).child(h.name));
    out = out.child(muted(
        format!("{} | license {} | tier cap: {}", h.status, h.license, h.cap),
        theme,
    ));
    if h.breaker_open {
        out = out.child(
            div()
                .text_color(theme.status_red)
                .child("Circuit breaker open after repeated failures."),
        );
    }
    if let Some(w) = h.warning {
        out = out.child(
            div()
                .text_color(theme.status_red)
                .child(format!("AGPL, external, installed by you. {w}")),
        );
    }
    out.child(buttons)
}

fn queue_row(q: &QueuedCall, theme: &Theme, cx: &mut Context<HadesAppView>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(
            div()
                .text_color(theme.status_red)
                .child(format!("#{} {} {} [{}]", q.id, q.harness, q.tool, q.tier)),
        )
        .child(muted(q.summary.clone(), theme))
        .child(
            row()
                .child(button(
                    "Allow this call once",
                    HuntAction::Decide(q.id, true),
                    theme,
                    cx,
                ))
                .child(button("Deny", HuntAction::Decide(q.id, false), theme, cx)),
        )
}

fn snapshot_body(snap: &HuntSnapshot, theme: &Theme, cx: &mut Context<HadesAppView>) -> Vec<Div> {
    let mut harnesses = card("HARNESSES (OFF by default)", theme);
    for h in &snap.harnesses {
        harnesses = harnesses.child(harness_row(h, theme, cx));
    }
    let mut queue = card(
        "APPROVAL QUEUE (destructive-manual, password spraying, brute force)",
        theme,
    );
    if snap.queue.is_empty() {
        queue = queue.child(muted("Nothing waiting.", theme));
    }
    for q in &snap.queue {
        queue = queue.child(queue_row(q, theme, cx));
    }
    let mut recent = card("RECENT EVIDENCE (all harnesses)", theme);
    if snap.evidence.is_empty() {
        recent = recent.child(muted("No tool calls recorded yet.", theme));
    }
    let lines = snap.evidence.iter().map(|l| div().child(l.clone()));
    vec![
        scope_card(&snap.scope, theme),
        harnesses,
        queue,
        recent.children(lines),
    ]
}

pub fn section(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
    let theme = &state.theme;
    let (busy, error, snapshot) = {
        let p = panel();
        (p.busy, p.error.clone(), p.snapshot.clone())
    };
    let head = row()
        .items_center()
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_xs()
                .child("HUNTING"),
        )
        .child(button("Refresh", HuntAction::Refresh, theme, cx))
        .child(muted(if busy { "Working…" } else { "" }, theme).text_xs());
    let mut body = div().flex().flex_col().gap_2().child(head);
    if !error.is_empty() {
        body = body.child(div().text_xs().text_color(theme.status_red).child(error));
    }
    // A snapshot of another folder must never be shown (or acted on) here.
    match snapshot.filter(|s| s.workspace == state.workspace.root) {
        Some(snap) => {
            if !snap.message.is_empty() {
                body = body.child(div().text_xs().child(snap.message.clone()));
            }
            body.children(snapshot_body(&snap, theme, cx))
        }
        None => body.child(muted("Press Refresh to load the hunting harnesses.", theme).text_xs()),
    }
    .into_any_element()
}
