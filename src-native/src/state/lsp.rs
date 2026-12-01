use super::*;

#[derive(Clone)]
pub struct LanguageState {
    // Standalone Pure Rust LSP Engine
    pub lsp: Arc<Mutex<crate::editor::engine::lsp::LspManager>>,
    // Ext-Host Sidecar Bridge
    pub ext_host: Arc<Mutex<crate::editor::engine::vsx::ext_host::ExtHostBridge>>,
    // LSP Advanced Language Features
    pub code_actions: crate::editor::engine::code_actions::CodeActionState,
    pub rename: crate::editor::engine::rename::RenameState,
    pub references: crate::editor::engine::references::ReferencesState,
    pub sticky_scroll: crate::editor::engine::sticky_scroll::StickyScrollModel,
    pub minimap: crate::editor::engine::minimap::MinimapModel,
    pub bracket_pairs: crate::editor::engine::bracket_pairs::BracketPairState,
    pub multi_cursor: crate::editor::engine::multi_cursor::MultiCursorState,
    // Hover Tooltip State
    pub hover_info: Option<crate::editor::engine::vsx::languages::HoverInfo>,
    pub hover_row: usize,
    pub minimap_hover: Option<(usize, f32)>,
}

impl HadesNativeState {
    /// Synchronize active LSP client and notify didOpen for active tab
    pub fn sync_lsp_for_active_tab(&mut self) {
        let (lang, path, content) = match self.active_tab() {
            Some(tab) => {
                if tab.model.language == "plaintext" || tab.model.language.is_empty() {
                    self.vsx.language_services.active_lsp = None;
                    return;
                }
                (
                    tab.model.language.clone(),
                    PathBuf::from(&tab.path),
                    tab.lines.join("\n"),
                )
            }
            None => {
                self.vsx.language_services.active_lsp = None;
                return;
            }
        };

        if lang == "plaintext" || content.len() > 1_000_000 {
            self.vsx.language_services.active_lsp = None;
            return;
        }

        if let Ok(mut mgr) = self.lang.lsp.lock() {
            if let Some(client) = mgr.ensure_client(&lang) {
                let _ = client.did_open(&path, &lang, &content);
                self.vsx.language_services.active_lsp = Some(client);
            } else {
                self.vsx.language_services.active_lsp = None;
            }
        }

        if let Ok(bridge) = self.lang.ext_host.lock() {
            bridge.document_opened(&path, &lang, &content);
        }
    }

    /// Push edits to the language server once typing pauses, then pull its
    /// diagnostics. Called from the UI tick; returns true if the active tab's
    /// diagnostics changed (so the caller can repaint). The text copy and the
    /// socket write happen on a worker thread: a 1 MB buffer is not something
    /// to serialise on the UI thread four times a second.
    pub fn sync_lsp_changes(&mut self) -> bool {
        const DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(300);
        let Some(client) = self.vsx.language_services.active_lsp.clone() else {
            return false;
        };
        let Some(tab) = self.active_tab_mut() else {
            return false;
        };
        if tab.lsp_dirty_at.is_some_and(|t| t.elapsed() >= DEBOUNCE) {
            tab.lsp_dirty_at = None;
            let path = PathBuf::from(&tab.path);
            let text = tab.lines.join("\n");
            let c = client.clone();
            std::thread::spawn(move || {
                let _ = c.did_change(&path, &text);
                // Pull-only servers (current rust-analyzer) never push after an edit.
                let _ = c.pull_diagnostics(&path);
            });
        } else if client.take_refresh_request() {
            let path = PathBuf::from(&tab.path);
            let c = client.clone();
            std::thread::spawn(move || {
                let _ = c.pull_diagnostics(&path);
            });
        }
        let path = PathBuf::from(&tab.path);
        let diags = self.vsx.language_services.get_diagnostics(&path);
        match self.active_tab_mut() {
            Some(tab) if tab.model.diagnostics != diags => {
                tab.model.diagnostics = diags;
                true
            }
            _ => false,
        }
    }

    /// Pull latest diagnostics from LSP and language registry into active tab model
    pub fn refresh_active_tab_diagnostics(&mut self) {
        let path = match self.active_tab() {
            Some(tab) => PathBuf::from(&tab.path),
            None => return,
        };
        let diags = self.vsx.language_services.get_diagnostics(&path);
        if let Some(tab) = self.active_tab_mut() {
            tab.model.diagnostics = diags;
        }
    }

    /// Format document for active tab using LSP formatting or native toolchain
    pub fn format_active_tab(&mut self) -> bool {
        let (path, content, tab_size) = match self.active_tab() {
            Some(t) => (PathBuf::from(&t.path), t.lines.join("\n"), t.model.tab_size),
            None => return false,
        };

        if let Some(edits) = self
            .vsx
            .language_services
            .format_document(&path, &content, tab_size, true)
        {
            if !edits.is_empty() {
                if let Some(t) = self.active_tab_mut() {
                    t.model.apply_text_edits(&edits);
                    t.lines = t.model.buffer.lines().to_vec();
                    t.refresh_line_tokens();
                    t.dirty = true;
                    self.status_message = format!("Formatted {}", t.title);
                    return true;
                }
            }
        }
        false
    }

    /// Query and open Code Actions / Quick Fixes menu for the active cursor/selection
    pub fn trigger_code_actions_for_active_tab(&mut self) {
        let (path, row, col) = match self.active_tab() {
            Some(t) => (PathBuf::from(&t.path), t.cursor_row, t.cursor_col),
            None => return,
        };

        let actions = self
            .vsx
            .language_services
            .get_code_actions(&path, row, 0, row, col.max(1));
        if !actions.is_empty() {
            self.lang.code_actions.open(actions, row, col);
        } else {
            self.status_message = "No code actions available".to_string();
        }
    }

    /// Apply the currently selected Code Action
    pub fn apply_selected_code_action(&mut self) -> bool {
        let action = match self.lang.code_actions.selected_action() {
            Some(a) => a.clone(),
            None => return false,
        };

        let mut applied = false;
        if let Some(ws_edit) = action.edit {
            for (path, edits) in ws_edit.changes {
                for tab in &mut self.editor.tabs {
                    if tab.path == path {
                        tab.model.apply_text_edits(&edits);
                        tab.lines = tab.model.buffer.lines().to_vec();
                        tab.refresh_line_tokens();
                        tab.dirty = true;
                        applied = true;
                    }
                }
            }
        }

        self.lang.code_actions.close();
        if applied {
            self.status_message = format!("Applied: {}", action.title);
        }
        applied
    }

    /// Trigger rename symbol session for the word under the cursor
    pub fn trigger_rename_for_active_tab(&mut self) {
        let (path, row, col, word) = match self.active_tab_mut() {
            Some(t) => {
                let w = t.model.current_word_at_cursor();
                (PathBuf::from(&t.path), t.cursor_row, t.cursor_col, w)
            }
            None => return,
        };

        if word.is_empty() {
            self.status_message = "No symbol at cursor to rename".to_string();
            return;
        }

        self.lang.rename.open(word, row, col, path);
    }

    /// Commit rename symbol across workspace
    pub fn commit_rename(&mut self) -> bool {
        if !self.lang.rename.has_changed() {
            self.lang.rename.close();
            return false;
        }

        let path = self.lang.rename.file_path.clone();
        let row = self.lang.rename.row;
        let col = self.lang.rename.col;
        let new_name = self.lang.rename.new_name.clone();

        let ws_edit = self
            .vsx
            .language_services
            .rename_symbol(&path, row, col, &new_name);
        self.lang.rename.close();

        if let Some(edit) = ws_edit {
            let mut edit_count = 0;
            for (edit_path, edits) in edit.changes {
                for tab in &mut self.editor.tabs {
                    if tab.path == edit_path {
                        tab.model.apply_text_edits(&edits);
                        tab.lines = tab.model.buffer.lines().to_vec();
                        tab.refresh_line_tokens();
                        tab.dirty = true;
                        edit_count += edits.len();
                    }
                }
            }
            self.status_message =
                format!("Renamed symbol to '{}' ({} edits)", new_name, edit_count);
            true
        } else {
            self.status_message = "Rename failed: LSP returned no edits".to_string();
            false
        }
    }

    /// Build the inputs for a references query (lines, path, symbol, row, col)
    /// from the active tab, without performing the blocking LSP call. The
    /// HadesAppView wrapper runs the query off the UI thread.
    pub fn references_query_for_active_tab(
        &mut self,
    ) -> Option<(Vec<String>, PathBuf, String, usize, usize)> {
        let t = self.active_tab_mut()?;
        let word = t.model.current_word_at_cursor();
        Some((
            t.lines.clone(),
            PathBuf::from(&t.path),
            word,
            t.cursor_row,
            t.cursor_col,
        ))
    }

    /// Query all references to symbol under cursor and open references peek panel
    pub fn find_references_for_active_tab(&mut self) {
        let (lines, path, row, col, word) = match self.active_tab_mut() {
            Some(t) => {
                let w = t.model.current_word_at_cursor();
                (
                    t.lines.clone(),
                    PathBuf::from(&t.path),
                    t.cursor_row,
                    t.cursor_col,
                    w,
                )
            }
            None => return,
        };

        if word.is_empty() {
            self.status_message = "No symbol at cursor for references".to_string();
            return;
        }

        let refs = self
            .vsx
            .language_services
            .find_references(&lines, &path, row, col);
        if !refs.is_empty() {
            let count = refs.len();
            self.lang.references.open(word.clone(), refs, row, col);
            self.status_message = format!("Found {} reference(s) for '{}'", count, word);
        } else {
            self.status_message = format!("No references found for '{}'", word);
        }
    }
}

impl LanguageState {
    pub fn new(root: &Path) -> Self {
        Self {
            lsp: Arc::new(Mutex::new(crate::editor::engine::lsp::LspManager::new(root.to_path_buf()))),
            ext_host: Arc::new(Mutex::new(crate::editor::engine::vsx::ext_host::ExtHostBridge::spawn(root))),
            code_actions: crate::editor::engine::code_actions::CodeActionState::new(),
            rename: crate::editor::engine::rename::RenameState::new(),
            references: crate::editor::engine::references::ReferencesState::new(),
            sticky_scroll: crate::editor::engine::sticky_scroll::StickyScrollModel::new(),
            minimap: crate::editor::engine::minimap::MinimapModel::new(),
            bracket_pairs: crate::editor::engine::bracket_pairs::BracketPairState::default(),
            multi_cursor: crate::editor::engine::multi_cursor::MultiCursorState::default(),
            hover_info: None,
            hover_row: 0,
            minimap_hover: None,
        }
    }
}
