//! Mermaid tab: toolbar, diagram tabs and the pan/zoom canvas.

use super::mermaid_actions as act;
use super::mermaid_session::{MermaidSession, View};
use super::outcome::Outcome;
use super::pan_zoom::{bounds_probe, wheel_factor};
use super::widgets::{banner, button, toolbar, ClickExt};
use crate::app_state::HadesNativeState;
use crate::panels::live_frame::painted;
use crate::HadesAppView;
use gpui_kit::gpui::*;

pub fn render_mermaid_tab(
    state: &HadesNativeState,
    key: &str,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;
    let Some(s) = state.visual.mermaid.get(key) else {
        return div()
            .p_4()
            .text_color(theme.text_muted)
            .child("Diagram session closed.")
            .into_any_element();
    };
    let view = s.view();
    if matches!(view, View::Pending) {
        s.poller.schedule(cx);
    }
    let (vp, content) = (s.bounds.size(), s.content_size());
    let ready = matches!(&view, View::Done(o) if matches!(**o, Outcome::Ready { .. }));
    let failed = match &view {
        View::Done(o) => match &**o {
            Outcome::Failed(d) => Some(d.clone()),
            Outcome::Ready { .. } => None,
        },
        View::Pending => None,
    };

    let mut root = div().flex().flex_col().size_full().bg(theme.bg_editor);
    root = root.child(render_toolbar(state, s, key, ready, (vp, content), cx));
    if s.diagrams.len() > 1 {
        root = root.child(render_tabs(state, s, key, cx));
    }
    if let Some(note) = &s.notice {
        root = root.child(banner(note.clone(), rgba(0x22c55e22)).text_color(theme.text_primary));
    }
    if let (View::Done(o), false) = (&view, s.show_source) {
        if let Outcome::Ready { fix, .. } = &**o {
            if *fix != visual::mermaid::Fix::None {
                let label = match fix {
                    visual::mermaid::Fix::Aggressive => {
                        "Rendered after dropping styling the parser rejected."
                    }
                    _ => "Rendered after automatic syntax repair.",
                };
                root = root.child(
                    banner(label, rgba(0xeab30822))
                        .text_color(theme.text_primary)
                        .child(div().flex_1())
                        .child(button(theme, "Apply to source", false).click(
                            cx,
                            key,
                            act::apply_fix,
                        )),
                );
            }
        }
    }
    if let Some(diags) = &failed {
        root = root.child(act::render_error_banner(state, s, key, diags, cx));
    }
    let body = if failed.is_some() || s.show_source {
        act::render_source(state, s, failed.as_deref().unwrap_or(&[]))
    } else {
        render_canvas(state, s, key, &view, vp, content, cx)
    };
    root.child(body).into_any_element()
}

fn render_toolbar(
    state: &HadesNativeState,
    s: &MermaidSession,
    key: &str,
    ready: bool,
    (vp, content): ((f32, f32), (f32, f32)),
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    toolbar(theme)
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .mr_2()
                .child(s.title.clone()),
        )
        .child(button(theme, "−", false).click(cx, key, act::zoom_out))
        .child(
            button(theme, format!("{}%", s.pz.percent(vp, content)), false).click(
                cx,
                key,
                act::actual_size,
            ),
        )
        .child(button(theme, "+", false).click(cx, key, act::zoom_in))
        .child(button(theme, "Fit", s.pz.is_fit()).click(cx, key, act::fit))
        .child(
            button(
                theme,
                if s.show_source { "Diagram" } else { "Source" },
                s.show_source,
            )
            .click(cx, key, act::toggle_source),
        )
        .child(button(theme, "Copy source", false).click(cx, key, act::copy_source))
        .children(ready.then(|| button(theme, "Copy SVG", false).click(cx, key, act::copy_svg)))
        .children(ready.then(|| button(theme, "Export SVG", false).click(cx, key, act::export_svg)))
        .children(ready.then(|| button(theme, "Export PNG", false).click(cx, key, act::export_png)))
}

fn render_tabs(
    state: &HadesNativeState,
    s: &MermaidSession,
    key: &str,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap_1()
        .px_2()
        .py_1()
        .border_b_1()
        .border_color(theme.border_subtle)
        .children(s.diagrams.iter().enumerate().map(|(i, d)| {
            let key = key.to_string();
            let title: String = d.title.chars().take(28).collect();
            button(theme, title, i == s.active).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
                    if let Some(s) = this.state.visual.mermaid.get_mut(&key) {
                        s.select(i);
                    }
                    cx.notify();
                }),
            )
        }))
}

fn render_canvas(
    state: &HadesNativeState,
    s: &MermaidSession,
    key: &str,
    view: &View,
    vp: (f32, f32),
    content: (f32, f32),
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;
    let (zoom, pan) = s.pz.transform(vp, content);
    let (k_down, k_move, k_up, k_wheel) = (
        key.to_string(),
        key.to_string(),
        key.to_string(),
        key.to_string(),
    );
    let surface = div()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .overflow_hidden()
        .bg(rgb(0x1e2028))
        .cursor_grab()
        .child(bounds_probe(&s.bounds))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, _w, _cx| {
                if let Some(s) = this.state.visual.mermaid.get_mut(&k_down) {
                    let at = s.bounds.local(e.position);
                    s.pz.drag_start(at);
                }
            }),
        )
        .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _w, cx| {
            if !e.dragging() {
                return;
            }
            if let Some(s) = this.state.visual.mermaid.get_mut(&k_move) {
                let (v, c, at) = (
                    s.bounds.size(),
                    s.content_size(),
                    s.bounds.local(e.position),
                );
                if s.pz.drag_to(at, v, c) {
                    cx.notify();
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _e: &MouseUpEvent, _w, _cx| {
                if let Some(s) = this.state.visual.mermaid.get_mut(&k_up) {
                    s.pz.drag_end();
                }
            }),
        )
        .on_scroll_wheel(cx.listener(move |this, e: &ScrollWheelEvent, _w, cx| {
            if let Some(s) = this.state.visual.mermaid.get_mut(&k_wheel) {
                let (v, c, at) = (
                    s.bounds.size(),
                    s.content_size(),
                    s.bounds.local(e.position),
                );
                s.pz.zoom_at(wheel_factor(e.delta), at, v, c);
                cx.notify();
            }
        }));
    match view {
        View::Done(o) => match &**o {
            Outcome::Ready { image, natural, .. } => surface
                .child(
                    img(painted(image.clone()))
                        .absolute()
                        .left(px(pan.0))
                        .top(px(pan.1))
                        .w(px(natural.0 * zoom))
                        .h(px(natural.1 * zoom))
                        .object_fit(ObjectFit::Fill),
                )
                .into_any_element(),
            Outcome::Failed(_) => surface.into_any_element(),
        },
        View::Pending => surface
            .child(
                div()
                    .p_4()
                    .text_xs()
                    .text_color(theme.text_subtle)
                    .child("Rendering diagram…"),
            )
            .into_any_element(),
    }
}
