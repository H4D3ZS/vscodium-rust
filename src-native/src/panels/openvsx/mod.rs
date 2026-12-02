//! "VS Code (Open VSX)" section of the extensions panel.
//!
//! Installs language extensions from open-vsx.org and runs only their native language
//! server (separate process, after the user approves the exact command). No extension JS.
//! State is panel-local so this module does not touch the shared app state.

mod actions;
mod view;

pub use actions::search;

use crate::app_state::HadesNativeState;
use crate::HadesAppView;
use ::engine::domain::shell::editor_engine::lsp::ext_servers;
use gpui_kit::gpui::*;
use openvsx::api::SearchEntry;
use openvsx::installed::load_all;
use std::sync::{Mutex, MutexGuard, OnceLock};

/// One installed extension, flattened for rendering.
#[derive(Clone)]
pub struct Row {
    pub id: String,
    pub publisher: String,
    pub version: String,
    pub status: String,
    /// Exact command line the user is asked to approve (publisher/version shown beside it).
    pub command: Option<String>,
    pub enabled: bool,
    pub awaiting_approval: bool,
}

#[derive(Default)]
pub struct PanelState {
    pub results: Vec<SearchEntry>,
    pub searched_query: Option<String>,
    pub search_generation: u64,
    pub searching: bool,
    pub search_message: String,
    pub rows: Vec<Row>,
    pub loaded: bool,
    pub known_ids: Vec<String>,
    /// Non-empty while a network action runs.
    pub busy: String,
    pub message: String,
}

pub fn panel() -> MutexGuard<'static, PanelState> {
    static S: OnceLock<Mutex<PanelState>> = OnceLock::new();
    S.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

/// Re-read the extension cache into `rows`.
pub fn refresh_rows() {
    let cache = ext_servers::cache_dir();
    let registry = ext_servers::registry(&cache);
    let loaded = load_all(&cache, &registry, &ext_servers::which);
    let rows = loaded
        .iter()
        .map(|l| {
            let spec = l.launch_spec();
            Row {
                id: l.entry.id.clone(),
                publisher: l.entry.publisher.clone(),
                version: l.entry.version.clone(),
                status: l.status(),
                command: spec.map(|s| s.display()),
                enabled: l.entry.enabled,
                awaiting_approval: spec
                    .is_some_and(|s| l.entry.approved.as_deref() != Some(&s.display())),
            }
        })
        .collect();
    let mut p = panel();
    p.rows = rows;
    p.known_ids = registry.ids().into_iter().map(ToOwned::to_owned).collect();
    p.loaded = true;
}

pub fn clear_search() {
    let mut state = panel();
    state.search_generation = state.search_generation.wrapping_add(1);
    state.searched_query = None;
    state.searching = false;
    state.search_message.clear();
    state.results.clear();
}

pub fn installed_count() -> usize {
    if !panel().loaded {
        refresh_rows();
    }
    panel().rows.len()
}

pub fn render_marketplace(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    view::render_marketplace(state, cx)
}

pub fn render_installed(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    view::render_installed(state, cx)
}
