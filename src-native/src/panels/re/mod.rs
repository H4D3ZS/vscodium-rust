//! Reverse Engineering panel: open a file, browse its overview, sections,
//! imports, strings, findings and functions, and decompile a function through
//! the user's own Ghidra or IDA. Analysis is the `re` crate's, static and
//! read-only; the file is never executed.
//!
//! Opening a file here is the user's explicit approval of that exact file for
//! the agent's `re_*` tools (see `scope::file_target`). Tabs are virtual:
//! `re://<canonical path>`, each backed by a [`session::ReSession`].

mod job;
mod session;
mod sidebar;
mod tables;
mod view;

use crate::app_state::HadesNativeState;
use crate::state::editor::OpenTab;
use session::{ReSession, Tab};
use std::collections::HashMap;
use std::path::Path;

pub use sidebar::{register_commands, RePanel};
pub use view::render_active_tab;

const PREFIX: &str = "re://";
const MAX_SESSIONS: usize = 8;

#[derive(Default)]
pub struct ReState {
    sessions: HashMap<String, ReSession>,
    /// Filter box text (keyboard capture target).
    pub filter: String,
}

/// Sessions own threads; a cloned state starts with none.
impl Clone for ReState {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl HadesNativeState {
    /// Approve and open `path` (chosen by the user) in the RE view.
    pub fn open_re_file(&mut self, path: &Path) {
        let base = self.workspace.root.clone();
        let canon = match engine::domain::security::scope::file_target::approve_file(
            &path.to_string_lossy(),
            &base,
        ) {
            Ok(p) => p,
            Err(e) => {
                self.toast_manager.push_warning(&e);
                return;
            }
        };
        let key = format!("{PREFIX}{}", canon.to_string_lossy());
        if self.re.sessions.len() >= MAX_SESSIONS && !self.re.sessions.contains_key(&key) {
            let live: Vec<String> = self.editor.tabs.iter().map(|t| t.path.clone()).collect();
            self.re.sessions.retain(|k, _| live.contains(k));
        }
        if self.re.sessions.len() >= MAX_SESSIONS && !self.re.sessions.contains_key(&key) {
            self.toast_manager.push_warning("Close an RE tab first");
            return;
        }
        self.re
            .sessions
            .entry(key.clone())
            .or_insert_with(|| ReSession::new(canon.clone()));
        let title = canon
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.activate_re_tab(&key, &format!("{title} \u{b7} RE"));
    }

    fn activate_re_tab(&mut self, key: &str, title: &str) {
        let idx = match self.editor.tabs.iter().position(|t| t.path == key) {
            Some(i) => i,
            None => {
                self.editor.tabs.push(OpenTab::new(
                    key.to_string(),
                    title.to_string(),
                    String::new(),
                ));
                self.editor.tabs.len() - 1
            }
        };
        self.editor.active_idx = Some(idx);
        self.save_session();
    }

    pub fn re_set_tab(&mut self, key: &str, tab: Tab) {
        if let Some(s) = self.re.sessions.get_mut(key) {
            s.tab = tab;
        }
    }

    pub fn re_decompile(&mut self, key: &str, function: &str, asm: bool) {
        if let Some(s) = self.re.sessions.get_mut(key) {
            s.decompile(function, asm);
        }
    }

    pub fn re_close_decompilation(&mut self, key: &str) {
        if let Some(s) = self.re.sessions.get_mut(key) {
            s.decompilation = None;
        }
    }
}
