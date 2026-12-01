//! JSON graph mode: laid-out boxes and edges on a pan/zoom canvas.

use super::json_actions as act;
use super::json_session::JsonSession;
use super::pan_zoom::{bounds_probe, wheel_factor};
use crate::app_state::HadesNativeState;
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::sync::Arc;
use visual::json::{Graph, GraphNode, Tree, HEADER_H, ROW_H};

/// Below this zoom, rows are dropped and boxes are drawn as plain shapes.
const TEXT_ZOOM: f32 = 0.45;

pub fn render_graph(
    state: &HadesNativeState,
    s: &JsonSession,
    key: &str,
    tree: &Tree,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let graph = s.graph(tree);
    let content = (graph.width.max(1.0), graph.height.max(1.0));
    let vp = s.bounds.size();
    let (zoom, pan) = s.pz.transform(vp, content);
    let (k_down, k_move, k_up, k_wheel) = (
        key.to_string(),
        key.to_string(),
        key.to_string(),
        key.to_string(),
    );

    let edges: Arc<Vec<[f32; 4]>> = Arc::new(edge_points(&graph, zoom, pan));
    let paint_edges = edges.clone();
    let boxes = graph
        .nodes
        .iter()
        .filter(|n| visible(n, zoom, pan, vp))
        .map(|n| render_box(state, n, zoom, pan, key, cx))
        .collect::<Vec<_>>();
    let hidden = graph.hidden;

    div()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .overflow_hidden()
        .bg(rgb(0x0f1117))
        .cursor_grab()
        .child(bounds_probe(&s.bounds))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    for e in paint_edges.iter() {
                        let (o, w) = (bounds.origin, px(1.5));
                        let at = |x: f32, y: f32| point(o.x + px(x), o.y + px(y));
                        let mid = (e[0] + e[2]) / 2.0;
                        let mut b = PathBuilder::stroke(w);
                        b.move_to(at(e[0], e[1]));
                        b.cubic_bezier_to(at(e[2], e[3]), at(mid, e[1]), at(mid, e[3]));
                        if let Ok(path) = b.build() {
                            window.paint_path(path, rgb(0x6366f1));
                        }
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, _w, _cx| {
                if let Some(s) = this.state.visual.json.get_mut(&k_down) {
                    let at = s.bounds.local(e.position);
                    s.pz.drag_start(at);
                }
            }),
        )
        .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _w, cx| {
            if !e.dragging() {
                return;
            }
            if let Some(s) = this.state.visual.json.get_mut(&k_move) {
                let at = s.bounds.local(e.position);
                let size = s.bounds.size();
                let content = this_content(s);
                if s.pz.drag_to(at, size, content) {
                    cx.notify();
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _e: &MouseUpEvent, _w, _cx| {
                if let Some(s) = this.state.visual.json.get_mut(&k_up) {
                    s.pz.drag_end();
                }
            }),
        )
        .on_scroll_wheel(cx.listener(move |this, e: &ScrollWheelEvent, _w, cx| {
            if let Some(s) = this.state.visual.json.get_mut(&k_wheel) {
                let at = s.bounds.local(e.position);
                let size = s.bounds.size();
                let content = this_content(s);
                s.pz.zoom_at(wheel_factor(e.delta), at, size, content);
                cx.notify();
            }
        }))
        .children(boxes)
        .child(graph_controls(state, key, hidden, graph.nodes.len(), cx))
        .into_any_element()
}

/// Content size of the cached graph (the layout is cached after first build).
fn this_content(s: &JsonSession) -> (f32, f32) {
    s.cached_graph_size().unwrap_or((800.0, 600.0))
}

fn graph_controls(
    state: &HadesNativeState,
    key: &str,
    hidden: usize,
    shown: usize,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    use super::widgets::button;
    let theme = &state.theme;
    let key = key.to_string();
    let mk = |label: &'static str, f: fn(&mut JsonSession, (f32, f32), (f32, f32))| {
        let key = key.clone();
        button(theme, label, false).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
                if let Some(s) = this.state.visual.json.get_mut(&key) {
                    let (v, c) = (s.bounds.size(), this_content(s));
                    f(s, v, c);
                }
                cx.notify();
            }),
        )
    };
    div()
        .absolute()
        .right(px(10.0))
        .bottom(px(10.0))
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child(if hidden > 0 {
                    format!("{shown} boxes · +{hidden} more not shown")
                } else {
                    format!("{shown} boxes")
                }),
        )
        .child(mk("−", |s, v, c| s.pz.zoom_center(0.8, v, c)))
        .child(mk("+", |s, v, c| s.pz.zoom_center(1.25, v, c)))
        .child(mk("Fit", |s, _, _| s.pz.fit()))
}

fn visible(n: &GraphNode, zoom: f32, pan: (f32, f32), vp: (f32, f32)) -> bool {
    let (x, y) = (pan.0 + n.x * zoom, pan.1 + n.y * zoom);
    x < vp.0 && y < vp.1 && x + n.w * zoom > 0.0 && y + n.h * zoom > 0.0
}

fn edge_points(g: &Graph, zoom: f32, pan: (f32, f32)) -> Vec<[f32; 4]> {
    g.edges
        .iter()
        .map(|e| {
            let (a, b) = (&g.nodes[e.from], &g.nodes[e.to]);
            let y1 = a.y + HEADER_H + (e.row as f32 + 0.5) * ROW_H;
            let y2 = b.y + HEADER_H / 2.0;
            [
                pan.0 + (a.x + a.w) * zoom,
                pan.1 + y1 * zoom,
                pan.0 + b.x * zoom,
                pan.1 + y2 * zoom,
            ]
        })
        .collect()
}

fn render_box(
    state: &HadesNativeState,
    n: &GraphNode,
    zoom: f32,
    pan: (f32, f32),
    key: &str,
    cx: &mut Context<HadesAppView>,
) -> Div {
    let theme = &state.theme;
    let font = px(11.0 * zoom);
    let mut b = div()
        .absolute()
        .left(px(pan.0 + n.x * zoom))
        .top(px(pan.1 + n.y * zoom))
        .w(px(n.w * zoom))
        .h(px(n.h * zoom))
        .rounded(px(6.0 * zoom))
        .bg(rgb(0x1a1d27))
        .border_1()
        .border_color(rgb(0xa78bfa))
        .overflow_hidden()
        .font_family("Cascadia Code, Menlo, Consolas, monospace")
        .text_size(font)
        .child(
            div()
                .h(px(HEADER_H * zoom))
                .px(px(10.0 * zoom))
                .flex()
                .items_center()
                .text_color(rgb(0xa78bfa))
                .font_weight(FontWeight::BOLD)
                .child(n.title.clone()),
        );
    if zoom < TEXT_ZOOM {
        return b;
    }
    for r in &n.rows {
        let key = key.to_string();
        let target = r.target;
        let marker = match (r.is_container, r.collapsed) {
            (true, true) => " +",
            (true, false) => " −",
            _ => "",
        };
        let mut row = div()
            .h(px(ROW_H * zoom))
            .px(px(10.0 * zoom))
            .flex()
            .items_center()
            .gap_1()
            .text_color(theme.text_primary)
            .child(format!("{}:", r.key))
            .child(
                div()
                    .text_color(if r.is_container {
                        rgb(0xa78bfa)
                    } else {
                        rgb(0x4ade80)
                    })
                    .child(format!("{}{marker}", r.value)),
            );
        if r.is_container {
            row = row
                .cursor_pointer()
                .hover(|s| s.bg(theme.bg_hover))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
                        act::click_graph_row(this, &key, target);
                        cx.notify();
                    }),
                );
        }
        b = b.child(row);
    }
    if n.more_rows > 0 {
        b = b.child(
            div()
                .h(px(ROW_H * zoom))
                .px(px(10.0 * zoom))
                .text_color(theme.text_subtle)
                .child(format!("+{} more", n.more_rows)),
        );
    }
    b
}
