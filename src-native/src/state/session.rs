use super::*;

impl HadesNativeState {
    /// Generates a deterministic workspace identifier using FNV-1a 64-bit hashing.
    /// Incorporates normalized case-insensitive path string and folder name slug.
    pub fn workspace_id(workspace: &Path) -> String {
        let norm = workspace
            .canonicalize()
            .unwrap_or_else(|_| workspace.to_path_buf());
        let norm_str = norm.to_string_lossy();
        let key = if cfg!(windows) {
            norm_str.to_lowercase().replace('/', "\\")
        } else {
            norm_str.to_string()
        };

        let mut hash: u64 = 0xcbf29ce484222325;
        for &byte in key.as_bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }

        let folder_name = workspace
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "workspace".to_string());
        let slug: String = folder_name
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        format!("{}_{:016x}", if slug.is_empty() { "ws" } else { &slug }, hash)
    }

    /// Dedicated session file location for a specific workspace.
    pub fn workspace_session_file(&self, workspace: &Path) -> PathBuf {
        let dir = self
            .session_dir
            .clone()
            .unwrap_or_else(|| dirs::home_dir().map(|h| h.join(".vscodium-rust")).unwrap_or_default());
        let ws_id = Self::workspace_id(workspace);
        dir.join("workspaces").join(ws_id).join("session.json")
    }

    /// Save state specifically for a workspace folder.
    pub fn save_workspace_session(&self, workspace: &Path) {
        let file = self.workspace_session_file(workspace);
        self.save_session_to(&file);
    }

    /// Load state specifically for a workspace folder.
    pub fn load_workspace_session(&mut self, workspace: &Path) -> bool {
        let file = self.workspace_session_file(workspace);
        if file.exists() {
            self.load_session_from(&file)
        } else {
            false
        }
    }

    pub fn save_session(&self) {
        let dir = self
            .session_dir
            .clone()
            .unwrap_or_else(|| dirs::home_dir().map(|h| h.join(".vscodium-rust")).unwrap_or_default());
        let _ = std::fs::create_dir_all(&dir);
        self.save_session_to(&dir.join("session.json"));
        if self.workspace.is_open && self.workspace.root.is_dir() {
            self.save_workspace_session(&self.workspace.root);
        }
    }

    pub fn save_session_to(&self, file: &Path) {
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let session = WorkspaceSession {
            open_tabs: self
                .editor.tabs
                .iter()
                .map(|t| OpenTabSession {
                    path: t.path.clone(),
                    cursor_row: t.cursor_row,
                    cursor_col: t.cursor_col,
                    scroll_row: t.scroll_row,
                    is_pinned: t.is_pinned,
                })
                .collect(),
            active_tab_idx: self.editor.active_idx,
            workspace_root: if self.workspace.is_open && self.workspace.root.is_dir() {
                Some(self.workspace.root.clone())
            } else {
                None
            },
            secondary_open_tabs: self
                .editor.secondary_tabs
                .iter()
                .map(|t| OpenTabSession {
                    path: t.path.clone(),
                    cursor_row: t.cursor_row,
                    cursor_col: t.cursor_col,
                    scroll_row: t.scroll_row,
                    is_pinned: t.is_pinned,
                })
                .collect(),
            secondary_active_tab_idx: self.editor.active_secondary_idx,
            is_split_editor: self.editor.is_split,
            split_horizontal: self.editor.split_horizontal,
            left_sidebar_open: self.layout.left_open,
            right_sidebar_open: self.layout.right_open,
            iphone_preview_open: self.layout.iphone_open,
            bottom_panel_open: self.layout.bottom_open,
            sidebar_width: self.layout.sidebar_width,
            right_sidebar_width: self.layout.right_sidebar_width,
            iphone_preview_width: self.layout.iphone_width,
            bottom_panel_height: self.layout.bottom_height,
            vision_chat_enabled: self.vision_chat_enabled,
            active_activity: self.layout.activity,
            active_right_tab: self.layout.right_tab,
            active_bottom_tab: self.layout.bottom_tab,
        };
        if let Ok(json) = serde_json::to_string_pretty(&session) {
            let _ = std::fs::write(file, json);
        }
    }

    pub fn load_session(&mut self) -> bool {
        let dir = self
            .session_dir
            .clone()
            .unwrap_or_else(|| dirs::home_dir().map(|h| h.join(".vscodium-rust")).unwrap_or_default());
        let global_file = dir.join("session.json");
        if let Ok(content) = std::fs::read_to_string(&global_file) {
            if let Ok(session) = serde_json::from_str::<WorkspaceSession>(&content) {
                if let Some(ref ws) = session.workspace_root {
                    if ws.is_dir() {
                        let ws_file = self.workspace_session_file(ws);
                        if ws_file.exists() && self.load_session_from(&ws_file) {
                            return true;
                        }
                    }
                }
            }
        }
        self.load_session_from(&global_file)
    }

    pub fn load_session_from(&mut self, file: &Path) -> bool {
        if let Ok(content) = std::fs::read_to_string(file) {
            if let Ok(session) = serde_json::from_str::<WorkspaceSession>(&content) {
                if let Some(ref ws) = session.workspace_root {
                    if ws.is_dir() {
                        self.workspace.root = ws.clone();
                        self.workspace.is_open = true;
                        self.refresh_file_tree();
                        self.sync_engine_root(ws.clone());
                    }
                }
                let mut restored_tabs = Vec::new();
                for tab_sess in session.open_tabs {
                    let p = Path::new(&tab_sess.path);
                    let resolved = if p.is_absolute() {
                        p.to_path_buf()
                    } else if self.workspace.is_open {
                        self.workspace.root.join(p)
                    } else {
                        p.to_path_buf()
                    };
                    if resolved.exists() {
                        if let Ok(content) = std::fs::read_to_string(&resolved) {
                            let title = resolved
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            let mut tab = OpenTab::new(
                                resolved.to_string_lossy().to_string(),
                                title,
                                content,
                            );
                            tab.model.tab_size = self.settings.tab_size;
                            tab.cursor_row = tab_sess.cursor_row;
                            tab.cursor_col = tab_sess.cursor_col;
                            tab.scroll_row = tab_sess.scroll_row;
                            tab.is_pinned = tab_sess.is_pinned;
                            tab.model
                                .set_cursor(tab_sess.cursor_row, tab_sess.cursor_col);
                            restored_tabs.push(tab);
                        }
                    }
                }

                let mut restored_sec = Vec::new();
                for tab_sess in session.secondary_open_tabs {
                    let p = Path::new(&tab_sess.path);
                    let resolved = if p.is_absolute() {
                        p.to_path_buf()
                    } else {
                        self.workspace.root.join(p)
                    };
                    if resolved.exists() {
                        if let Ok(content) = std::fs::read_to_string(&resolved) {
                            let title = resolved
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            let mut tab = OpenTab::new(
                                resolved.to_string_lossy().to_string(),
                                title,
                                content,
                            );
                            tab.model.tab_size = self.settings.tab_size;
                            tab.cursor_row = tab_sess.cursor_row;
                            tab.cursor_col = tab_sess.cursor_col;
                            tab.scroll_row = tab_sess.scroll_row;
                            tab.is_pinned = tab_sess.is_pinned;
                            tab.model
                                .set_cursor(tab_sess.cursor_row, tab_sess.cursor_col);
                            restored_sec.push(tab);
                        }
                    }
                }

                self.editor.tabs = restored_tabs;
                self.editor.active_idx = if self.editor.tabs.is_empty() {
                    None
                } else if let Some(idx) = session.active_tab_idx {
                    if idx < self.editor.tabs.len() {
                        Some(idx)
                    } else {
                        Some(0)
                    }
                } else {
                    Some(0)
                };

                if !restored_sec.is_empty() {
                    self.editor.secondary_tabs = restored_sec;
                    self.editor.is_split = session.is_split_editor;
                    self.editor.split_horizontal = session.split_horizontal;
                    if let Some(idx) = session.secondary_active_tab_idx {
                        if idx < self.editor.secondary_tabs.len() {
                            self.editor.active_secondary_idx = Some(idx);
                        } else {
                            self.editor.active_secondary_idx = Some(0);
                        }
                    } else {
                        self.editor.active_secondary_idx = Some(0);
                    }
                } else {
                    self.editor.secondary_tabs.clear();
                    self.editor.is_split = false;
                    self.editor.split_horizontal = false;
                    self.editor.active_secondary_idx = None;
                }


                self.layout.left_open = session.left_sidebar_open;
                self.layout.right_open = session.right_sidebar_open;
                self.layout.iphone_open = session.iphone_preview_open;
                self.layout.bottom_open = session.bottom_panel_open;
                self.layout.sidebar_width = session.sidebar_width;
                self.layout.right_sidebar_width = session.right_sidebar_width.max(360.0);
                self.layout.iphone_width = session.iphone_preview_width.max(320.0);
                self.layout.bottom_height = session.bottom_panel_height;
                self.vision_chat_enabled = session.vision_chat_enabled;
                self.layout.activity = if session.active_activity == ActivityTab::Settings {
                    ActivityTab::Explorer
                } else {
                    session.active_activity
                };
                self.layout.right_tab = session.active_right_tab;
                self.layout.bottom_tab = session.active_bottom_tab;

                self.sync_lsp_for_active_tab();
                return true;
            }
        }
        false
    }
}
