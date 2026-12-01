use super::*;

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
        let tab_size = self.default_tab_size;
        for tab in self.tabs.iter_mut().chain(self.secondary_tabs.iter_mut()) {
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
        let p = Path::new(path);
        let resolved = if p.is_absolute() {
            p.to_path_buf()
        } else if self.has_workspace {
            self.workspace_root.join(p)
        } else {
            p.to_path_buf()
        };
        let resolved_str = resolved.to_string_lossy().to_string();

        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.path == resolved_str || t.path == path)
        {
            self.active_tab_idx = Some(idx);
            self.sync_lsp_for_active_tab();
            self.save_session();
            return;
        }

        let title = resolved
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();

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
                tab.model.tab_size = self.default_tab_size;
                self.tabs.push(tab);
                self.active_tab_idx = Some(self.tabs.len() - 1);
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
                    Ok(text) => (text, Some(TabPreview::Document { kind: office.label().to_string() })),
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
        tab.model.tab_size = self.default_tab_size;
        tab.markdown_reader_mode = false;
        tab.preview = preview;
        self.tabs.push(tab);
        self.active_tab_idx = Some(self.tabs.len() - 1);
        self.save_session();
    }

    pub fn open_settings_tab(&mut self) {
        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.is_settings || t.path == "hades://settings")
        {
            self.active_tab_idx = Some(idx);
            self.save_session();
            return;
        }
        let tab = OpenTab::new_settings();
        self.tabs.push(tab);
        self.active_tab_idx = Some(self.tabs.len() - 1);
        self.save_session();
    }

    pub fn open_canvas(&mut self, id: &str) {
        let Some(canvas) = self.canvases.iter().find(|c| c.id == id) else {
            self.toast_manager
                .push_error(&format!("Canvas '{id}' not found"));
            return;
        };
        let path = format!("canvas://{id}");
        if let Some(idx) = self.tabs.iter().position(|t| t.path == path) {
            self.active_tab_idx = Some(idx);
            self.save_session();
            return;
        }
        let title = canvas.title.clone();
        let tab = OpenTab::new(path, title, spec_to_json(canvas));
        self.tabs.push(tab);
        self.active_tab_idx = Some(self.tabs.len() - 1);
        self.save_session();
    }

    pub fn refresh_canvases(&mut self) {
        self.canvases = load_canvases(&self.workspace_root);
    }

    pub fn select_tab(&mut self, idx: usize) {
        if idx < self.tabs.len() {
            self.active_tab_idx = Some(idx);
            self.sync_lsp_for_active_tab();
            self.save_session();
        }
    }

    pub fn close_tab(&mut self, idx: usize) {
        if idx < self.tabs.len() {
            self.tabs.remove(idx);
            if self.tabs.is_empty() {
                self.active_tab_idx = None;
            } else if let Some(cur) = self.active_tab_idx {
                if cur >= self.tabs.len() {
                    self.active_tab_idx = Some(self.tabs.len() - 1);
                }
            }
            self.sync_lsp_for_active_tab();
            self.save_session();
        }
    }

    pub fn active_tab(&self) -> Option<&OpenTab> {
        if self.is_split_editor && self.active_pane == 1 {
            if let Some(i) = self.active_secondary_tab_idx {
                return self.secondary_tabs.get(i);
            }
        }
        self.active_tab_idx.and_then(|i| self.tabs.get(i))
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut OpenTab> {
        if self.is_split_editor && self.active_pane == 1 {
            if let Some(i) = self.active_secondary_tab_idx {
                return self.secondary_tabs.get_mut(i);
            }
        }
        self.active_tab_idx.and_then(|i| self.tabs.get_mut(i))
    }

    pub fn split_editor(&mut self) {
        if !self.is_split_editor {
            self.is_split_editor = true;
            self.active_pane = 1;
            if let Some(cur_tab) = self.tabs.get(self.active_tab_idx.unwrap_or(0)).cloned() {
                self.secondary_tabs = vec![cur_tab];
                self.active_secondary_tab_idx = Some(0);
            }
        } else {
            self.split_horizontal = !self.split_horizontal;
        }
        self.sync_lsp_for_active_tab();
        self.save_session();
    }

    pub fn close_split_editor(&mut self) {
        self.is_split_editor = false;
        self.active_pane = 0;
        self.secondary_tabs.clear();
        self.active_secondary_tab_idx = None;
        self.sync_lsp_for_active_tab();
        self.save_session();
    }

    pub fn focus_pane(&mut self, pane: usize) {
        self.active_pane = pane;
        self.sync_lsp_for_active_tab();
    }

    pub fn select_secondary_tab(&mut self, idx: usize) {
        if idx < self.secondary_tabs.len() {
            self.active_secondary_tab_idx = Some(idx);
            self.active_pane = 1;
            self.sync_lsp_for_active_tab();
            self.save_session();
        }
    }

    pub fn close_secondary_tab(&mut self, idx: usize) {
        if idx < self.secondary_tabs.len() {
            self.secondary_tabs.remove(idx);
            if self.secondary_tabs.is_empty() {
                self.active_secondary_tab_idx = None;
                self.is_split_editor = false;
                self.active_pane = 0;
            } else if let Some(cur) = self.active_secondary_tab_idx {
                if cur >= self.secondary_tabs.len() {
                    self.active_secondary_tab_idx = Some(self.secondary_tabs.len() - 1);
                }
            }
            self.sync_lsp_for_active_tab();
            self.save_session();
        }
    }

    pub fn pin_tab(&mut self, idx: usize) {
        if let Some(tab) = self.tabs.get_mut(idx) {
            tab.is_pinned = true;
            self.save_session();
        }
    }

    pub fn unpin_tab(&mut self, idx: usize) {
        if let Some(tab) = self.tabs.get_mut(idx) {
            tab.is_pinned = false;
            self.save_session();
        }
    }

    pub fn toggle_pin_tab(&mut self, idx: usize) {
        if let Some(tab) = self.tabs.get_mut(idx) {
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
