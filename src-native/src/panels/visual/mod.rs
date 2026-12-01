//! Native Mermaid and JSON visualisers (pure logic lives in the `visual` crate).
//!
//! Tabs are virtual: `visual://mermaid/<id>` and `visual://json/<file path>`,
//! each backed by a session in [`VisualState`].

mod inline;
mod job;
mod json_actions;
mod json_graph_view;
mod json_session;
mod json_view;
mod mermaid_actions;
mod mermaid_ai;
mod mermaid_session;
mod mermaid_view;
mod outcome;
mod pan_zoom;
mod sidebar;
mod widgets;

use crate::app_state::HadesNativeState;
use crate::state::editor::OpenTab;
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::collections::HashMap;
use visual::mermaid::{parse_diagram_content, Diagram};

pub use inline::{render_mermaid_block, while_live};
pub use sidebar::{register_commands, status_action, JsonVisualPanel, MermaidPanel};

const MERMAID_PREFIX: &str = "visual://mermaid/";
const JSON_PREFIX: &str = "visual://json/";
/// Most sessions kept at once; closed tabs are pruned first.
const MAX_SESSIONS: usize = 16;
/// The agent's diagrams reuse one tab instead of piling up.
const CHAT_TAB: &str = "visual://mermaid/chat";

#[derive(Default)]
pub struct VisualState {
    pub(crate) mermaid: HashMap<String, mermaid_session::MermaidSession>,
    pub(crate) json: HashMap<String, json_session::JsonSession>,
    /// JSON search box text (keyboard capture target).
    pub search: String,
}

/// `HadesNativeState` is `Clone`, but sessions own threads and bitmaps; a clone
/// starts with none rather than sharing them.
impl Clone for VisualState {
    fn clone(&self) -> Self {
        Self::default()
    }
}

pub fn is_mermaid_file(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.ends_with(".mmd") || p.ends_with(".mermaid")
}

pub fn is_json_file(path: &str) -> bool {
    !path.starts_with("visual://") && path.to_ascii_lowercase().ends_with(".json")
}

/// Center-area view when the active tab is one of ours.
pub fn render_active_tab(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> Option<AnyElement> {
    let path = &state.active_tab()?.path;
    if path.starts_with(MERMAID_PREFIX) {
        Some(mermaid_view::render_mermaid_tab(state, path, cx))
    } else if path.starts_with(JSON_PREFIX) {
        Some(json_view::render_json_tab(state, path, cx))
    } else {
        None
    }
}

impl HadesNativeState {
    fn activate_virtual_tab(&mut self, path: &str, title: &str) {
        let live: Vec<String> = self.editor.tabs.iter().map(|t| t.path.clone()).collect();
        self.visual
            .mermaid
            .retain(|k, _| live.contains(k) || k == path);
        self.visual
            .json
            .retain(|k, _| live.contains(k) || k == path);
        let idx = match self.editor.tabs.iter().position(|t| t.path == path) {
            Some(i) => i,
            None => {
                self.editor.tabs.push(OpenTab::new(
                    path.to_string(),
                    title.to_string(),
                    String::new(),
                ));
                self.editor.tabs.len() - 1
            }
        };
        self.editor.active_idx = Some(idx);
        self.save_session();
    }

    /// Show diagrams in the shared Mermaid tab (replacing its contents).
    pub fn open_mermaid_diagrams(&mut self, title: &str, diagrams: Vec<Diagram>) {
        if diagrams.is_empty()
            || self.visual.mermaid.len() >= MAX_SESSIONS
                && !self.visual.mermaid.contains_key(CHAT_TAB)
        {
            return;
        }
        let tab_title = if diagrams.len() > 1 {
            format!("Diagrams ({})", diagrams.len())
        } else {
            title.to_string()
        };
        let session = mermaid_session::MermaidSession::new(tab_title.clone(), diagrams);
        self.visual.mermaid.insert(CHAT_TAB.to_string(), session);
        self.activate_virtual_tab(CHAT_TAB, &tab_title);
    }

    /// Open a `.mmd` / `.mermaid` file in the diagram view. Returns false when
    /// the file cannot be read (the caller falls back to the text editor).
    pub fn open_mermaid_file(&mut self, resolved: &std::path::Path) -> bool {
        let Ok(text) = std::fs::read_to_string(resolved) else {
            return false;
        };
        let name = widgets::file_name(&resolved.to_string_lossy());
        let mut diagrams = parse_diagram_content(&text);
        if let [only] = diagrams.as_mut_slice() {
            only.title = name.clone();
        }
        let path = format!("{MERMAID_PREFIX}file/{}", resolved.to_string_lossy());
        self.visual.mermaid.insert(
            path.clone(),
            mermaid_session::MermaidSession::new(name.clone(), diagrams),
        );
        self.activate_virtual_tab(&path, &name);
        true
    }

    /// Open the node-graph/tree view of the active JSON text tab.
    pub fn open_json_visual(&mut self) {
        let Some(tab) = self.active_tab().filter(|t| is_json_file(&t.path)) else {
            self.toast_manager.push_warning("Open a .json file first");
            return;
        };
        let (path, text) = (format!("{JSON_PREFIX}{}", tab.path), tab.content());
        let title = format!("{} · visual", widgets::file_name(&tab.path));
        self.visual
            .json
            .insert(path.clone(), json_session::JsonSession::new(text));
        self.activate_virtual_tab(&path, &title);
    }

    /// Diagrams found in the active markdown tab's mermaid fences.
    pub fn open_mermaid_from_active_tab(&mut self) {
        let found = self
            .active_tab()
            .map(|t| visual::mermaid::extract_diagrams(&t.content()))
            .unwrap_or_default();
        if found.is_empty() {
            self.toast_manager
                .push_warning("No ```mermaid blocks in the active file");
            return;
        }
        self.open_mermaid_diagrams("Diagram", found);
    }
}
