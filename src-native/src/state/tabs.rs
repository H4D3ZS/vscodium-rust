use super::*;

#[derive(Clone)]
pub struct EditorState {
    // Editor tabs & buffer state
    pub tabs: Vec<OpenTab>,
    pub active_idx: Option<usize>,
    pub is_split: bool,
    pub active_pane: usize,
    pub secondary_tabs: Vec<OpenTab>,
    pub active_secondary_idx: Option<usize>,
    pub split_ratio: f32,
    pub split_horizontal: bool,
    pub nav: crate::editor::nav_history::NavHistory,
    pub closed: crate::editor::nav_history::ClosedTabs,
}

impl HadesNativeState {
    pub fn toggle_markdown_preview(&mut self) {
        self.markdown_preview.is_open = !self.markdown_preview.is_open;
    }

    /// Replace an open tab's buffer with what is now on disk.
    pub(crate) fn reload_tab_from_disk(&mut self, path: &Path) {
        let target = path.to_string_lossy().to_string();
        let Ok(content) = std::fs::read_to_string(path) else {
            return;
        };
        let tab_size = self.settings.tab_size;
        for tab in self
            .editor
            .tabs
            .iter_mut()
            .chain(self.editor.secondary_tabs.iter_mut())
        {
            if tab.path == target {
                let title = tab.title.clone();
                let pinned = tab.is_pinned;
                let mut fresh = OpenTab::new(target.clone(), title, content.clone());
                fresh.model.tab_size = tab_size;
                fresh.is_pinned = pinned;
                *tab = fresh;
            }
        }
        self.sync_lsp_for_active_tab();
    }

    pub fn open_file(&mut self, path: &str) {
        self.nav_record();
        let p = Path::new(path);
        let resolved = if p.is_absolute() {
            p.to_path_buf()
        } else if self.workspace.is_open {
            self.workspace.root.join(p)
        } else {
            p.to_path_buf()
        };
        let resolved_str = resolved.to_string_lossy().to_string();

        if let Some(idx) = self
            .editor
            .tabs
            .iter()
            .position(|t| t.path == resolved_str || t.path == path)
        {
            self.editor.active_idx = Some(idx);
            self.sync_lsp_for_active_tab();
            self.save_session();
            return;
        }

        let title = resolved
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();

        if crate::panels::visual::is_mermaid_file(&resolved_str)
            && self.open_mermaid_file(&resolved)
        {
            return;
        }

        // Images and Office containers are not text; opening one used to fail
        // with "stream did not contain valid UTF-8" and no preview at all.
        let kind = doc_preview::classify(&resolved);
        if kind != doc_preview::PreviewKind::Text {
            self.open_preview_tab(&resolved, resolved_str, title, kind);
            return;
        }

        match std::fs::read_to_string(&resolved) {
            Ok(content) => {
                let mut tab = OpenTab::new(resolved_str, title, content);
                tab.model.tab_size = self.settings.tab_size;
                self.editor.tabs.push(tab);
                self.editor.active_idx = Some(self.editor.tabs.len() - 1);
                self.sync_lsp_for_active_tab();
                self.save_session();
            }
            Err(e) => {
                // An unknown extension can still be binary; sniff before
                // reporting a UTF-8 error the user cannot act on.
                let head = std::fs::File::open(&resolved)
                    .ok()
                    .and_then(|mut f| {
                        use std::io::Read;
                        let mut buf = vec![0u8; 512];
                        f.read(&mut buf).ok().map(|n| {
                            buf.truncate(n);
                            buf
                        })
                    })
                    .unwrap_or_default();
                let sniffed = doc_preview::classify_bytes(&head);
                if sniffed != doc_preview::PreviewKind::Text {
                    self.open_preview_tab(&resolved, resolved_str, title, sniffed);
                } else {
                    self.toast_manager
                        .push_error(&format!("Cannot open {}: {}", path, e));
                }
            }
        }
    }

    /// Open a tab for a file the text editor cannot hold: decode an image,
    /// extract an Office container's text, or explain why neither is possible.
    pub(crate) fn open_preview_tab(
        &mut self,
        resolved: &Path,
        resolved_str: String,
        title: String,
        kind: doc_preview::PreviewKind,
    ) {
        use doc_preview::PreviewKind;

        let (content, preview) = match kind {
            PreviewKind::Image => match decode_image_file(resolved) {
                Ok((img, w, h)) => (
                    format!("{title} — {w}×{h}"),
                    Some(TabPreview::Image(img, w, h)),
                ),
                Err(e) => (
                    format!("{title}\n\nCould not decode this image: {e}"),
                    Some(TabPreview::Unviewable { note: e }),
                ),
            },
            PreviewKind::Office(office) => {
                match std::fs::read(resolved)
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| doc_preview::extract_office_text(&bytes, office))
                {
                    Ok(text) => (
                        text,
                        Some(TabPreview::Document {
                            kind: office.label().to_string(),
                        }),
                    ),
                    Err(e) => (
                        format!("{title}\n\n{} could not be read: {e}", office.label()),
                        Some(TabPreview::Unviewable { note: e }),
                    ),
                }
            }
            PreviewKind::External(label) => {
                let note = format!("{label} files open in your system viewer.");
                (
                    format!("{title}\n\n{note}"),
                    Some(TabPreview::Unviewable { note }),
                )
            }
            PreviewKind::Binary | PreviewKind::Text => {
                let size = std::fs::metadata(resolved).map(|m| m.len()).unwrap_or(0);
                let note = format!("Binary file · {size} bytes");
                (
                    format!("{title}\n\n{note}"),
                    Some(TabPreview::Unviewable { note }),
                )
            }
        };

        let mut tab = OpenTab::new(resolved_str, title, content);
        tab.model.tab_size = self.settings.tab_size;
        tab.markdown_reader_mode = false;
        tab.preview = preview;
        self.editor.tabs.push(tab);
        self.editor.active_idx = Some(self.editor.tabs.len() - 1);
        self.save_session();
    }

    pub fn open_settings_tab(&mut self) {
        if let Some(idx) = self
            .editor
            .tabs
            .iter()
            .position(|t| t.is_settings || t.path == "hades://settings")
        {
            self.editor.active_idx = Some(idx);
            self.save_session();
            return;
        }
        let tab = OpenTab::new_settings();
        self.editor.tabs.push(tab);
        self.editor.active_idx = Some(self.editor.tabs.len() - 1);
        self.save_session();
    }

    /// The directory a Save-As defaults to: the open workspace, else None (home).
    pub fn workspace_save_dir(&self) -> Option<std::path::PathBuf> {
        (self.workspace.is_open && self.workspace.root.is_dir())
            .then(|| self.workspace.root.clone())
    }

    /// Save the active untitled buffer as `name` under `dir` (default: workspace/
    /// home). Writes the file, re-points the tab, refreshes the tree. Returns the
    /// success toast text, or an error message for the input box.
    pub fn save_untitled_as(
        &mut self,
        name: &str,
        dir: Option<std::path::PathBuf>,
    ) -> Result<String, String> {
        let base = dir.unwrap_or_else(|| self.workspace_or_home());
        let resolved = base.join(name);
        if resolved.exists() {
            return Err("File already exists".to_string());
        }
        if let Some(parent) = resolved.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let content = self
            .active_tab_mut()
            .map(|t| t.model.content())
            .unwrap_or_default();
        std::fs::write(&resolved, &content).map_err(|e| format!("Failed to save: {e}"))?;
        self.repoint_active_tab(&resolved.to_string_lossy(), name);
        self.refresh_file_tree();
        Ok(format!("Saved {name}"))
    }

    /// Turn the active (untitled) buffer into a real saved file at `path` with
    /// `title`; keeps content/cursor, re-detects language, clears untitled.
    pub fn repoint_active_tab(&mut self, path: &str, title: &str) {
        if let Some(tab) = self.active_tab() {
            let content = tab.content().to_string();
            let fresh = OpenTab::new(path.to_string(), title.to_string(), content);
            if let Some(t) = self.active_tab_mut() {
                let (row, col, scroll) = (t.cursor_row, t.cursor_col, t.scroll_row);
                *t = fresh;
                t.cursor_row = row;
                t.cursor_col = col;
                t.scroll_row = scroll;
            }
        }
        self.sync_lsp_for_active_tab();
        self.save_session();
    }

    /// Open a fresh in-memory untitled buffer (no file written to disk). The
    /// name has no extension; it is chosen when the user saves.
    pub fn open_untitled(&mut self) {
        self.nav_record();
        let mut n = 1usize;
        let used: std::collections::HashSet<String> =
            self.editor.tabs.iter().map(|t| t.title.clone()).collect();
        while used.contains(&format!("untitled-{n}")) {
            n += 1;
        }
        let tab = OpenTab::new_untitled(&format!("untitled-{n}"));
        self.editor.tabs.push(tab);
        self.editor.active_idx = Some(self.editor.tabs.len() - 1);
        self.save_session();
    }

    pub fn open_canvas(&mut self, id: &str) {
        let Some(canvas) = self.canvases.iter().find(|c| c.id == id) else {
            self.toast_manager
                .push_error(&format!("Canvas '{id}' not found"));
            return;
        };
        let path = format!("canvas://{id}");
        if let Some(idx) = self.editor.tabs.iter().position(|t| t.path == path) {
            self.editor.active_idx = Some(idx);
            self.save_session();
            return;
        }
        let title = canvas.title.clone();
        let tab = OpenTab::new(path, title, spec_to_json(canvas));
        self.editor.tabs.push(tab);
        self.editor.active_idx = Some(self.editor.tabs.len() - 1);
        self.save_session();
    }

    pub fn refresh_canvases(&mut self) {
        self.canvases = load_canvases(&self.workspace.root);
    }

    pub fn select_tab(&mut self, idx: usize) {
        if idx < self.editor.tabs.len() {
            self.nav_record();
            self.editor.active_idx = Some(idx);
            self.sync_lsp_for_active_tab();
            self.save_session();
        }
    }

    pub fn close_tab(&mut self, idx: usize) {
        if idx < self.editor.tabs.len() {
            self.remember_closed_tab(idx);
            self.editor.tabs.remove(idx);
            if self.editor.tabs.is_empty() {
                self.editor.active_idx = None;
            } else if let Some(cur) = self.editor.active_idx {
                if cur >= self.editor.tabs.len() {
                    self.editor.active_idx = Some(self.editor.tabs.len() - 1);
                }
            }
            self.sync_lsp_for_active_tab();
            self.save_session();
        }
    }

    pub fn active_tab(&self) -> Option<&OpenTab> {
        if self.editor.is_split && self.editor.active_pane == 1 {
            if let Some(i) = self.editor.active_secondary_idx {
                return self.editor.secondary_tabs.get(i);
            }
        }
        self.editor.active_idx.and_then(|i| self.editor.tabs.get(i))
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut OpenTab> {
        if self.editor.is_split && self.editor.active_pane == 1 {
            if let Some(i) = self.editor.active_secondary_idx {
                return self.editor.secondary_tabs.get_mut(i);
            }
        }
        self.editor
            .active_idx
            .and_then(|i| self.editor.tabs.get_mut(i))
    }

    pub fn split_editor(&mut self) {
        if !self.editor.is_split {
            self.editor.is_split = true;
            self.editor.active_pane = 1;
            if let Some(cur_tab) = self
                .editor
                .tabs
                .get(self.editor.active_idx.unwrap_or(0))
                .cloned()
            {
                self.editor.secondary_tabs = vec![cur_tab];
                self.editor.active_secondary_idx = Some(0);
            }
        } else {
            self.editor.split_horizontal = !self.editor.split_horizontal;
        }
        self.sync_lsp_for_active_tab();
        self.save_session();
    }

    pub fn close_split_editor(&mut self) {
        self.editor.is_split = false;
        self.editor.active_pane = 0;
        self.editor.secondary_tabs.clear();
        self.editor.active_secondary_idx = None;
        self.sync_lsp_for_active_tab();
        self.save_session();
    }

    pub fn focus_pane(&mut self, pane: usize) {
        self.editor.active_pane = pane;
        self.sync_lsp_for_active_tab();
    }

    pub fn select_secondary_tab(&mut self, idx: usize) {
        if idx < self.editor.secondary_tabs.len() {
            self.editor.active_secondary_idx = Some(idx);
            self.editor.active_pane = 1;
            self.sync_lsp_for_active_tab();
            self.save_session();
        }
    }

    pub fn close_secondary_tab(&mut self, idx: usize) {
        if idx < self.editor.secondary_tabs.len() {
            self.editor.secondary_tabs.remove(idx);
            if self.editor.secondary_tabs.is_empty() {
                self.editor.active_secondary_idx = None;
                self.editor.is_split = false;
                self.editor.active_pane = 0;
            } else if let Some(cur) = self.editor.active_secondary_idx {
                if cur >= self.editor.secondary_tabs.len() {
                    self.editor.active_secondary_idx = Some(self.editor.secondary_tabs.len() - 1);
                }
            }
            self.sync_lsp_for_active_tab();
            self.save_session();
        }
    }

    pub fn pin_tab(&mut self, idx: usize) {
        if let Some(tab) = self.editor.tabs.get_mut(idx) {
            tab.is_pinned = true;
            self.save_session();
        }
    }

    pub fn unpin_tab(&mut self, idx: usize) {
        if let Some(tab) = self.editor.tabs.get_mut(idx) {
            tab.is_pinned = false;
            self.save_session();
        }
    }

    pub fn toggle_pin_tab(&mut self, idx: usize) {
        if let Some(tab) = self.editor.tabs.get_mut(idx) {
            tab.is_pinned = !tab.is_pinned;
            self.save_session();
        }
    }

    pub fn toggle_active_markdown_reader_mode(&mut self) {
        if let Some(tab) = self.active_tab_mut() {
            tab.markdown_reader_mode = !tab.markdown_reader_mode;
        }
    }
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active_idx: None,
            is_split: false,
            active_pane: 0,
            secondary_tabs: Vec::new(),
            active_secondary_idx: None,
            split_ratio: 0.5,
            split_horizontal: false,
            nav: Default::default(),
            closed: Default::default(),
        }
    }
}
