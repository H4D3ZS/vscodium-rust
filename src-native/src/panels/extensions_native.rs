//! ".rs-vsix" category of the extensions panel: installed `ext-host-wasm`
//! extensions, their capabilities, enable/disable, and the approval prompts.

use crate::app_state::HadesNativeState;
use crate::theme::Theme;
use crate::HadesAppView;
use ext_host::{Entry, ExtensionManager, Status};
use gpui_kit::gpui::*;
use std::sync::Arc;

/// What kind of extension an entry is. .rs-vsix entries are listed here; Open VSX
/// entries live in the Marketplace/Installed categories.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtKind {
    RsVsix,
    OpenVsx,
}

impl ExtKind {
    pub fn label(self) -> &'static str {
        match self {
            ExtKind::RsVsix => ".rs-vsix",
            ExtKind::OpenVsx => "VS Code (Open VSX)",
        }
    }
}

/// Runs `f` on a worker thread (it may execute wasm), then drains extension
/// notifications into toasts and repaints.
fn run_bg(
    cx: &mut Context<HadesAppView>,
    window: &mut Window,
    mgr: Arc<ExtensionManager>,
    f: impl FnOnce(&ExtensionManager) -> Result<(), String> + Send + 'static,
) {
    cx.spawn_in(window, async move |this, cx| {
        let m = mgr.clone();
        let res = cx.background_executor().spawn(async move { f(&m) }).await;
        let _ = this.update_in(cx, |this, _w, cx| {
            if let Err(e) = res {
                this.state.toast_manager.push_error(&e);
            }
            for (id, n) in mgr.drain_notifications() {
                let msg = format!("{id}: {}", n.message);
                match n.level {
                    ext_host::Level::Error => this.state.toast_manager.push_error(&msg),
                    ext_host::Level::Warning => this.state.toast_manager.push_warning(&msg),
                    _ => this.state.toast_manager.push_info(&msg),
                }
            }
            cx.notify();
        });
    })
    .detach();
}

fn button(label: &str, theme: &Theme, primary: bool) -> Div {
    div()
        .px_2()
        .py_0p5()
        .rounded(px(4.0))
        .text_xs()
        .cursor_pointer()
        .border_1()
        .border_color(if primary { theme.accent } else { theme.border_subtle })
        .text_color(if primary { theme.accent } else { theme.text_muted })
        .hover(|s| s.text_color(theme.text_primary))
        .child(label.to_string())
}

fn status_label(s: &Status, theme: &Theme) -> (String, Rgba) {
    match s {
        Status::Running => ("running".into(), theme.status_green),
        Status::Disabled => ("disabled".into(), theme.text_subtle),
        Status::NeedsApproval => ("needs approval".into(), theme.status_yellow),
        Status::NeedsUnsandboxedApproval => ("no OS sandbox here: needs your consent".into(), theme.status_yellow),
        Status::CrashDisabled => ("disabled after repeated crashes".into(), theme.status_red),
        Status::Failed(e) => (format!("failed: {e}"), theme.status_red),
    }
}

fn render_entry(e: &Entry, mgr: &Arc<ExtensionManager>, theme: &Theme, cx: &mut Context<HadesAppView>) -> Div {
    let id = e.manifest.id.clone();
    let (label, color) = status_label(&e.status, theme);
    let disabled = matches!(e.status, Status::Disabled | Status::CrashDisabled);
    let mut card = div()
        .flex()
        .flex_col()
        .gap_1()
        .p_2()
        .rounded(px(4.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .flex_row()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(format!("[{}] {} {}{}", ExtKind::RsVsix.label(), e.manifest.name, e.manifest.version, if e.workspace { "  (workspace)" } else { "" })),
                )
                .child(div().text_xs().text_color(color).child(label)),
        )
        .child(div().text_xs().text_color(theme.text_subtle).child(format!("{}  {}", e.manifest.id, e.manifest.description)));
    card = card.child(div().text_xs().text_color(theme.text_subtle).child(format!("source: {}", e.dir.display())));
    for cap in &e.manifest.capabilities {
        let pending = e.pending.contains(cap);
        let mark = if pending { "needs approval" } else { "approved" };
        card = card.child(div().text_xs().text_color(if pending { theme.status_yellow } else { theme.text_muted }).child(
            format!("{} - {} [{mark}]", cap.as_str(), cap.describe()),
        ));
    }
    let mut row = div().flex().flex_row().gap_2().pt_1();
    if e.status == Status::NeedsApproval {
        let (m, id) = (mgr.clone(), id.clone());
        row = row.child(button("Approve, build and run", theme, true).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_this, _e, w, cx| {
                let id = id.clone();
                run_bg(cx, w, m.clone(), move |m| m.approve(&id).map_err(|e| e.to_string()));
            }),
        ));
    } else if e.status == Status::NeedsUnsandboxedApproval {
        let (m, id) = (mgr.clone(), id.clone());
        row = row.child(button("Run unsandboxed (risky)", theme, true).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_this, _e, w, cx| {
                let id = id.clone();
                run_bg(cx, w, m.clone(), move |m| m.allow_unsandboxed(&id).map_err(|e| e.to_string()));
            }),
        ));
    }
    let (m, tid) = (mgr.clone(), id.clone());
    row = row.child(button(if disabled { "Enable" } else { "Disable" }, theme, false).on_mouse_down(
        MouseButton::Left,
        cx.listener(move |_this, _e, w, cx| {
            let tid = tid.clone();
            run_bg(cx, w, m.clone(), move |m| m.set_enabled(&tid, disabled).map_err(|e| e.to_string()));
        }),
    ));
    card.child(row)
}

pub fn render_native_category(state: &HadesNativeState, theme: &Theme, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let mgr = state.lang.ext_host.clone();
    let entries = mgr.entries();
    let mut col = div().flex().flex_col().gap_2();
    let m = mgr.clone();
    col = col.child(
        div()
            .flex()
            .flex_row()
            .justify_between()
            .items_center()
            .child(div().text_xs().text_color(theme.text_subtle).child(format!(
                "Sandboxed native extensions (.rs-vsix) in {}",
                crate::state::native_ext::user_dir().display()
            )))
            .child(button("Reload", theme, false).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_this, _e, w, cx| run_bg(cx, w, m.clone(), |m| {
                    m.reload();
                    Ok(())
                })),
            )),
    );
    if entries.is_empty() {
        col = col.child(div().text_xs().text_color(theme.text_muted).child("No .rs-vsix extensions installed. See docs/extensions.md."));
    }
    for e in &entries {
        col = col.child(render_entry(e, &mgr, theme, cx));
        for (ext_id, c) in mgr.commands().into_iter().filter(|(i, _)| *i == e.manifest.id) {
            let (m, cmd) = (mgr.clone(), c.id.clone());
            col = col.child(button(&format!("Run: {}", c.title), theme, false).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_this, _e, w, cx| {
                    let (ext_id, cmd) = (ext_id.clone(), cmd.clone());
                    run_bg(cx, w, m.clone(), move |m| m.run_command(&ext_id, &cmd));
                }),
            ));
        }
    }
    for (_, s) in mgr.status_items() {
        col = col.child(div().text_xs().text_color(theme.text_muted).child(format!("status bar: {}", s.text)));
    }
    col
}
