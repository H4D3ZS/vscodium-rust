//! Toolbar actions, export and AI repair for the Mermaid tab.

use super::mermaid_session::{MermaidSession, View};
use super::outcome::Outcome;
use super::widgets::{banner, button, file_name};
use crate::app_state::HadesNativeState;
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::sync::Arc;
use visual::mermaid::{rasterize_png, Diag};

type Cx<'a> = Context<'a, HadesAppView>;

fn with_view(
    this: &mut HadesAppView,
    key: &str,
    f: impl FnOnce(&mut MermaidSession, (f32, f32), (f32, f32)),
) {
    if let Some(s) = this.state.visual.mermaid.get_mut(key) {
        let (v, c) = (s.bounds.size(), s.content_size());
        f(s, v, c);
    }
}

pub fn zoom_in(this: &mut HadesAppView, key: &str, _cx: &mut Cx) {
    with_view(this, key, |s, v, c| s.pz.zoom_center(1.25, v, c));
}
pub fn zoom_out(this: &mut HadesAppView, key: &str, _cx: &mut Cx) {
    with_view(this, key, |s, v, c| s.pz.zoom_center(0.8, v, c));
}
pub fn actual_size(this: &mut HadesAppView, key: &str, _cx: &mut Cx) {
    with_view(this, key, |s, v, c| s.pz.actual_size(v, c));
}
pub fn fit(this: &mut HadesAppView, key: &str, _cx: &mut Cx) {
    with_view(this, key, |s, _, _| s.pz.fit());
}
pub fn toggle_source(this: &mut HadesAppView, key: &str, _cx: &mut Cx) {
    with_view(this, key, |s, _, _| s.show_source = !s.show_source);
}

/// Replace the diagram's source with the automatically repaired version.
pub fn apply_fix(this: &mut HadesAppView, key: &str, _cx: &mut Cx) {
    let Some(s) = this.state.visual.mermaid.get_mut(key) else {
        return;
    };
    let code = match s.view() {
        View::Done(o) => match &*o {
            Outcome::Ready { code, .. } => code.to_string(),
            Outcome::Failed(_) => return,
        },
        View::Pending => return,
    };
    s.set_code(code, "Applied the automatic repair to the source.");
}

pub fn copy_source(this: &mut HadesAppView, key: &str, cx: &mut Cx) {
    if let Some(s) = this.state.visual.mermaid.get(key) {
        cx.write_to_clipboard(ClipboardItem::new_string(s.code().to_string()));
        this.state.toast_manager.push_info("Diagram source copied");
    }
}

fn ready_svg(s: &MermaidSession) -> Option<Arc<String>> {
    match s.view() {
        View::Done(o) => match &*o {
            Outcome::Ready { svg, .. } => Some(svg.clone()),
            Outcome::Failed(_) => None,
        },
        View::Pending => None,
    }
}

pub fn copy_svg(this: &mut HadesAppView, key: &str, cx: &mut Cx) {
    if let Some(svg) = this.state.visual.mermaid.get(key).and_then(ready_svg) {
        cx.write_to_clipboard(ClipboardItem::new_string(svg.to_string()));
        this.state.toast_manager.push_info("SVG copied");
    }
}

fn export(this: &mut HadesAppView, key: &str, ext: &'static str) {
    let Some((svg, title)) = this
        .state
        .visual
        .mermaid
        .get(key)
        .and_then(|s| Some((ready_svg(s)?, s.title.clone())))
    else {
        return;
    };
    let stem: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let Some(path) = rfd::FileDialog::new()
        .set_file_name(format!("{stem}.{ext}"))
        .add_filter(ext.to_uppercase(), &[ext])
        .save_file()
    else {
        return;
    };
    let bytes = if ext == "png" {
        rasterize_png(&svg, 2.0, Some([30, 32, 40, 255]))
    } else {
        Ok(svg.as_bytes().to_vec())
    };
    let result = bytes.and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()));
    match result {
        Ok(()) => this
            .state
            .toast_manager
            .push_success(&format!("Saved {}", file_name(&path.to_string_lossy()))),
        Err(e) => this
            .state
            .toast_manager
            .push_error(&format!("Export failed: {e}")),
    }
}

pub fn export_svg(this: &mut HadesAppView, key: &str, _cx: &mut Cx) {
    export(this, key, "svg");
}
pub fn export_png(this: &mut HadesAppView, key: &str, _cx: &mut Cx) {
    export(this, key, "png");
}

/// Kick off the model repair; the result is applied only if the tab is still
/// showing the same source.
fn start_repair(this: &mut HadesAppView, key: &str, errors: Vec<Diag>, cx: &mut Cx) {
    let Some(s) = this.state.visual.mermaid.get_mut(key) else {
        return;
    };
    if s.repairing {
        return;
    }
    s.repairing = true;
    let (src, idx, key) = (s.code().to_string(), s.active, key.to_string());
    let sent = src.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(super::mermaid_ai::repair_blocking(&sent, &errors));
    });
    cx.spawn(async move |this, cx| {
        let result = rx.await.unwrap_or_else(|_| Err("repair cancelled".into()));
        let _ = this.update(cx, |app, cx| {
            apply_repair(app, &key, idx, &src, result);
            cx.notify();
        });
    })
    .detach();
}

fn apply_repair(
    app: &mut HadesAppView,
    key: &str,
    idx: usize,
    src: &str,
    result: Result<String, String>,
) {
    let Some(s) = app.state.visual.mermaid.get_mut(key) else {
        return;
    };
    s.repairing = false;
    match result {
        Ok(code) if s.active == idx && s.code() == src => {
            s.set_code(code, "Repaired by the local model.")
        }
        Ok(_) => {}
        Err(e) => app.state.toast_manager.push_error(&e),
    }
}

pub fn render_error_banner(
    state: &HadesNativeState,
    s: &MermaidSession,
    key: &str,
    diags: &[Diag],
    cx: &mut Cx,
) -> impl IntoElement {
    let theme = &state.theme;
    let first = diags.first().map(|d| d.to_string()).unwrap_or_default();
    let errors = diags.to_vec();
    let key = key.to_string();
    let label = if s.repairing {
        "Repairing…"
    } else {
        "Repair with AI"
    };
    banner(
        format!("Diagram has {} error(s): {first}", diags.len()),
        rgba(0xef444433),
    )
    .text_color(theme.text_primary)
    .child(div().flex_1())
    .child(button(theme, label, s.repairing).on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
            start_repair(this, &key, errors.clone(), cx);
            cx.notify();
        }),
    ))
}

/// Line-numbered source, with lines named by a diagnostic highlighted.
pub fn render_source(state: &HadesNativeState, s: &MermaidSession, diags: &[Diag]) -> AnyElement {
    let theme = &state.theme;
    let bad: Vec<u32> = diags.iter().filter_map(|d| d.line).collect();
    div()
        .id("mermaid_source")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .p_2()
        .font_family("Cascadia Code, Menlo, Consolas, monospace")
        .text_xs()
        .children(s.code().lines().take(500).enumerate().map(|(i, line)| {
            let hit = bad.contains(&(i as u32 + 1));
            div()
                .flex()
                .flex_row()
                .gap_2()
                .bg(if hit {
                    rgba(0xef444433)
                } else {
                    rgba(0x00000000)
                })
                .child(
                    div()
                        .w(px(32.0))
                        .text_color(theme.text_subtle)
                        .child((i + 1).to_string()),
                )
                .child(div().text_color(theme.text_primary).child(line.to_string()))
        }))
        .into_any_element()
}
