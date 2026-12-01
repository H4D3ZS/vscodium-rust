//! Click handlers for the JSON tab.

use super::json_session::{JsonSession, Mode};
use crate::HadesAppView;
use gpui_kit::gpui::*;
use visual::json::{NodeId, Tree};

/// Run `f` with the session and its parsed tree, when both exist.
fn with_tree(this: &mut HadesAppView, key: &str, f: impl FnOnce(&JsonSession, &Tree)) {
    let Some(s) = this.state.visual.json.get(key) else {
        return;
    };
    let Some(p) = s.parsed() else { return };
    if let Ok(t) = &*p {
        f(s, t);
    }
}

pub fn mode_tree(this: &mut HadesAppView, key: &str, _cx: &mut Context<HadesAppView>) {
    with_tree(this, key, |s, _| s.lock().mode = Mode::Tree);
}

pub fn mode_graph(this: &mut HadesAppView, key: &str, _cx: &mut Context<HadesAppView>) {
    with_tree(this, key, |s, _| s.lock().mode = Mode::Graph);
}

pub fn collapse_all(this: &mut HadesAppView, key: &str, _cx: &mut Context<HadesAppView>) {
    with_tree(this, key, |s, t| s.set_expanded_depth(t, 1));
}

pub fn expand_more(this: &mut HadesAppView, key: &str, _cx: &mut Context<HadesAppView>) {
    with_tree(this, key, |s, t| s.set_expanded_depth(t, 6));
}

fn step_hit(this: &mut HadesAppView, key: &str, forward: bool) {
    let query = this.state.visual.search.trim().to_string();
    with_tree(this, key, |s, t| {
        let found = s.search(t, &query);
        if found.hits.is_empty() {
            return;
        }
        let n = found.hits.len();
        let cur = s.lock().hit_cursor;
        let next = if forward {
            (cur + 1) % n
        } else {
            (cur + n - 1) % n
        };
        s.lock().hit_cursor = next;
        if let Some(row) = s.reveal(t, found.hits[next].id) {
            s.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
    });
}

pub fn next_hit(this: &mut HadesAppView, key: &str, _cx: &mut Context<HadesAppView>) {
    step_hit(this, key, true);
}

pub fn prev_hit(this: &mut HadesAppView, key: &str, _cx: &mut Context<HadesAppView>) {
    step_hit(this, key, false);
}

pub fn copy_path(this: &mut HadesAppView, key: &str, cx: &mut Context<HadesAppView>) {
    let mut text = None;
    with_tree(this, key, |s, t| {
        text = s.lock().selected.map(|id| t.path(id))
    });
    if let Some(text) = text {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        this.state.toast_manager.push_info("JSON path copied");
    }
}

/// Primitive strings copy raw (unquoted); containers copy pretty JSON, capped.
pub fn copy_value(this: &mut HadesAppView, key: &str, cx: &mut Context<HadesAppView>) {
    let mut text = None;
    with_tree(this, key, |s, t| {
        text = s.lock().selected.map(|id| match t.kind(id).is_container() {
            true => t.to_json(id, 1 << 20),
            false => t.value_text(id).to_string(),
        })
    });
    if let Some(text) = text {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        this.state.toast_manager.push_info("Value copied");
    }
}

/// Select a row, and toggle it when it is a container.
pub fn click_row(this: &mut HadesAppView, key: &str, id: NodeId) {
    with_tree(this, key, |s, t| {
        if t.kind(id).is_container() {
            s.toggle(t, id);
        }
        s.lock().selected = Some(id);
    });
}

/// Expand or collapse a graph box's container.
pub fn click_graph_row(this: &mut HadesAppView, key: &str, id: NodeId) {
    if let Some(s) = this.state.visual.json.get(key) {
        s.toggle_graph(id);
        s.lock().selected = Some(id);
    }
}
