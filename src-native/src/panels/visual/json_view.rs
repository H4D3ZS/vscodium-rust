//! JSON tab: toolbar, search and the virtualised tree.

use super::json_actions as act;
use super::json_graph_view::render_graph;
use super::json_session::{JsonSession, Mode, Parsed, SearchResult};
use super::widgets::{banner, button, toolbar, ClickExt};
use crate::app_state::HadesNativeState;
use crate::app_state::TextFieldCapture;
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::collections::HashSet;
use std::sync::Arc;
use visual::json::{Kind, Tree, VisibleRow};

pub fn render_json_tab(
    state: &HadesNativeState,
    key: &str,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;
    let Some(s) = state.visual.json.get(key) else {
        return div()
            .p_4()
            .text_color(theme.text_muted)
            .child("Visualisation closed.")
            .into_any_element();
    };
    let Some(parsed) = s.parsed() else {
        s.poller.schedule(cx);
        return div()
            .p_4()
            .text_xs()
            .text_color(theme.text_subtle)
            .child("Parsing JSON…")
            .into_any_element();
    };
    let Ok(tree) = &*parsed else {
        let msg = parsed
            .as_ref()
            .as_ref()
            .err()
            .map(ToString::to_string)
            .unwrap_or_default();
        return div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                banner(format!("Cannot visualise: {msg}"), rgba(0xef444433))
                    .text_color(theme.text_primary),
            )
            .into_any_element();
    };
    let query = state.visual.search.trim().to_string();
    let found = (!query.is_empty()).then(|| s.search(tree, &query));
    let mut root = div().flex().flex_col().size_full().bg(theme.bg_editor);
    root = root.child(render_toolbar(state, s, key, tree, found.as_deref(), cx));
    let body = match s.lock().mode {
        Mode::Tree => render_tree(state, s, key, &parsed, found, cx),
        Mode::Graph => render_graph(state, s, key, tree, cx),
    };
    root.child(body).into_any_element()
}

fn render_toolbar(
    state: &HadesNativeState,
    s: &JsonSession,
    key: &str,
    tree: &Tree,
    found: Option<&SearchResult>,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let mode = s.lock().mode;
    let capturing = state.text_capture == TextFieldCapture::VisualSearch;
    let q = &state.visual.search;
    let hits_label = found.map(|r| {
        let n = r.hits.len();
        let cursor = s.lock().hit_cursor + 1;
        format!(
            "{}/{}{}",
            if n == 0 { 0 } else { cursor },
            n,
            if r.more { "+" } else { "" }
        )
    });
    toolbar(theme)
        .child(button(theme, "Tree", mode == Mode::Tree).click(cx, key, act::mode_tree))
        .child(button(theme, "Graph", mode == Mode::Graph).click(cx, key, act::mode_graph))
        .child(
            div()
                .w(px(180.0))
                .px_2()
                .py_0p5()
                .rounded(px(4.0))
                .bg(theme.bg_input)
                .border_1()
                .border_color(if capturing {
                    theme.border_focus
                } else {
                    theme.border_subtle
                })
                .text_xs()
                .cursor_pointer()
                .text_color(if q.is_empty() {
                    theme.text_subtle
                } else {
                    theme.text_primary
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e: &MouseDownEvent, _w, cx| {
                        this.state.text_capture = TextFieldCapture::VisualSearch;
                        cx.notify();
                    }),
                )
                .child(if q.is_empty() {
                    "search keys and values".to_string()
                } else {
                    q.clone()
                }),
        )
        .children(hits_label.map(|l| div().text_xs().text_color(theme.text_muted).child(l)))
        .children(found.map(|_| button(theme, "◂", false).click(cx, key, act::prev_hit)))
        .children(found.map(|_| button(theme, "▸", false).click(cx, key, act::next_hit)))
        .child(button(theme, "Collapse", false).click(cx, key, act::collapse_all))
        .child(button(theme, "Expand", false).click(cx, key, act::expand_more))
        .children(s.lock().selected.map(|id| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(tree.path(id)),
                )
                .child(button(theme, "Copy path", false).click(cx, key, act::copy_path))
                .child(button(theme, "Copy value", false).click(cx, key, act::copy_value))
        }))
}

fn kind_color(kind: Kind) -> Rgba {
    match kind {
        Kind::String => rgb(0x4ade80),
        Kind::Number => rgb(0xfbbf24),
        Kind::Bool(_) => rgb(0xa78bfa),
        Kind::Null => rgb(0x94a3b8),
        _ => rgb(0xe5e9f0),
    }
}

fn render_tree(
    state: &HadesNativeState,
    s: &JsonSession,
    key: &str,
    parsed: &Arc<Parsed>,
    found: Option<Arc<SearchResult>>,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;
    let (rows, truncated, selected, count) = {
        let i = s.lock();
        (
            i.rows.clone(),
            i.rows_truncated,
            i.selected,
            rows_len(parsed),
        )
    };
    let hit_ids: Arc<HashSet<u32>> = Arc::new(
        found
            .map(|r| r.hits.iter().map(|h| h.id).collect())
            .unwrap_or_default(),
    );
    let (accent, muted, hover, sel_bg) = (
        theme.accent,
        theme.text_muted,
        theme.bg_hover,
        theme.bg_active,
    );
    let (key_owned, parsed) = (key.to_string(), parsed.clone());
    let list = uniform_list(
        "json_tree",
        rows.len(),
        cx.processor(move |view, range: std::ops::Range<usize>, _w, cx| {
            let Ok(t) = &*parsed else { return Vec::new() };
            let expanded = view
                .state
                .visual
                .json
                .get(&key_owned)
                .map(|s| s.lock().expanded.clone());
            range
                .filter_map(|ix| rows.get(ix).copied())
                .map(|vr| {
                    let open = expanded.as_ref().is_some_and(|e| e.contains(&vr.id));
                    let hit = hit_ids.contains(&vr.id);
                    let line = row(t, vr, open, (accent, muted));
                    let key = key_owned.clone();
                    line.bg(if selected == Some(vr.id) {
                        sel_bg
                    } else if hit {
                        rgba(0xeab30833)
                    } else {
                        rgba(0)
                    })
                    .hover(move |s| s.bg(hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
                            act::click_row(this, &key, vr.id);
                            cx.notify();
                        }),
                    )
                })
                .collect()
        }),
    )
    .track_scroll(&s.scroll)
    .flex_1();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .font_family("Cascadia Code, Menlo, Consolas, monospace")
        .text_xs()
        .child(list)
        .children(truncated.then(|| {
            div()
                .px_3()
                .py_1()
                .text_color(theme.status_yellow)
                .child("+ more rows not shown (collapse some nodes)")
        }))
        .child(
            div()
                .px_3()
                .py_0p5()
                .text_color(theme.text_subtle)
                .child(format!("{count} nodes")),
        )
        .into_any_element()
}

fn rows_len(p: &Arc<Parsed>) -> usize {
    p.as_ref().as_ref().map(Tree::len).unwrap_or(0)
}

fn row(t: &Tree, vr: VisibleRow, open: bool, (accent, muted): (Rgba, Rgba)) -> Div {
    let kind = t.kind(vr.id);
    let label = match (t.key(vr.id), t.index(vr.id)) {
        (Some(k), _) => k.to_string(),
        (None, Some(i)) => format!("[{i}]"),
        _ => "$".to_string(),
    };
    let chevron = match (kind.is_container(), open) {
        (false, _) => " ",
        (true, true) => "▾",
        (true, false) => "▸",
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .h(px(20.0))
        .pl(px(8.0 + f32::from(vr.depth) * 14.0))
        .cursor_pointer()
        .overflow_hidden()
        .child(div().w(px(10.0)).text_color(muted).child(chevron))
        .child(div().text_color(accent).child(label))
        .child(div().text_color(muted).child(":"))
        .child(
            div()
                .text_color(kind_color(kind))
                .child(t.summary(vr.id, 120)),
        )
}
