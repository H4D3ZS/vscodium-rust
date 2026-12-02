use super::*;
use std::io::{self, Write};

const MAX_SESSION_BYTES: u64 = 4 * 1024 * 1024;
const MAX_RESTORED_DOCUMENT_BYTES: u64 = 10 * 1024 * 1024;

fn read_session(path: &Path) -> Option<WorkspaceSession> {
    let text = core_kit::read_text_capped(path, MAX_SESSION_BYTES).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_session(path: &Path, session: &WorkspaceSession) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(session)?;
    if bytes.len() as u64 > MAX_SESSION_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "workspace session exceeds the saved session size limit",
        ));
    }
    let directory = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    temporary.write_all(&bytes)?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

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
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        format!(
            "{}_{:016x}",
            if slug.is_empty() { "ws" } else { &slug },
            hash
        )
    }

    /// Dedicated session file location for a specific workspace.
    pub fn workspace_session_file(&self, workspace: &Path) -> PathBuf {
        let dir = self.session_dir.clone().unwrap_or_else(|| {
            dirs::home_dir()
                .map(|h| h.join(".vscodium-rust"))
                .unwrap_or_default()
        });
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
        self.load_session_from(&file)
    }

    pub fn save_session(&self) {
        let dir = self.session_dir.clone().unwrap_or_else(|| {
            dirs::home_dir()
                .map(|h| h.join(".vscodium-rust"))
                .unwrap_or_default()
        });
        self.save_session_to(&dir.join("session.json"));
        if self.workspace.is_open && self.workspace.root.is_dir() {
            self.save_workspace_session(&self.workspace.root);
        }
    }

    pub fn save_session_to(&self, file: &Path) {
        let session = WorkspaceSession {
            open_tabs: self
                .editor
                .tabs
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
                .editor
                .secondary_tabs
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
        if let Err(error) = write_session(file, &session) {
            eprintln!("Could not save the workspace session: {error}");
        }
    }

    pub fn load_session(&mut self) -> bool {
        let dir = self.session_dir.clone().unwrap_or_else(|| {
            dirs::home_dir()
                .map(|h| h.join(".vscodium-rust"))
                .unwrap_or_default()
        });
        let global_file = dir.join("session.json");
        let Some(session) = read_session(&global_file) else {
            return false;
        };
        if let Some(workspace) = session.workspace_root.as_ref().filter(|path| path.is_dir()) {
            let workspace_file = self.workspace_session_file(workspace);
            if self.load_session_from(&workspace_file) {
                return true;
            }
        }
        self.apply_session(&session);
        true
    }

    pub fn load_session_from(&mut self, file: &Path) -> bool {
        let Some(session) = read_session(file) else {
            return false;
        };
        self.apply_session(&session);
        true
    }

    fn apply_session(&mut self, session: &WorkspaceSession) {
        if let Some(ws) = session.workspace_root.as_ref().filter(|ws| ws.is_dir()) {
            self.workspace.root = ws.clone();
            self.workspace.is_open = true;
            self.refresh_file_tree();
            self.sync_engine_root(ws.clone());
        }
        self.restore_session_tabs(session);
        self.restore_session_layout(session);
        self.sync_lsp_for_active_tab();
    }

    /// Re-open one saved tab if its file still exists. Relative paths resolve
    /// against the workspace root; `needs_open_workspace` keeps them as-is
    /// when no workspace is open.
    fn restore_tab(&self, ts: &OpenTabSession, needs_open_workspace: bool) -> Option<OpenTab> {
        let p = Path::new(&ts.path);
        let resolved = if p.is_absolute() || (needs_open_workspace && !self.workspace.is_open) {
            p.to_path_buf()
        } else {
            self.workspace.root.join(p)
        };
        let content = core_kit::read_text_capped(&resolved, MAX_RESTORED_DOCUMENT_BYTES).ok()?;
        let title = resolved
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let mut tab = OpenTab::new(resolved.to_string_lossy().to_string(), title, content);
        tab.configure_document(self.settings.tab_size);
        let last_row = tab.lines.len().saturating_sub(1);
        tab.cursor_row = ts.cursor_row.min(last_row);
        tab.cursor_col = ts.cursor_col.min(tab.model.buffer.line_len(tab.cursor_row));
        tab.scroll_row = ts.scroll_row.min(last_row);
        tab.is_pinned = ts.is_pinned;
        tab.model.set_cursor(tab.cursor_row, tab.cursor_col);
        Some(tab)
    }

    fn restore_tab_group(
        &self,
        saved: &[OpenTabSession],
        active: Option<usize>,
        needs_open_workspace: bool,
    ) -> (Vec<OpenTab>, Option<usize>) {
        let mut tabs = Vec::new();
        let mut restored_active = None;
        for (index, saved_tab) in saved.iter().enumerate() {
            if let Some(tab) = self.restore_tab(saved_tab, needs_open_workspace) {
                if active == Some(index) {
                    restored_active = Some(tabs.len());
                }
                tabs.push(tab);
            }
        }
        let active = restored_active.or_else(|| (!tabs.is_empty()).then_some(0));
        (tabs, active)
    }

    fn restore_session_tabs(&mut self, session: &WorkspaceSession) {
        let (tabs, active) =
            self.restore_tab_group(&session.open_tabs, session.active_tab_idx, true);
        let (secondary, active_secondary) = self.restore_tab_group(
            &session.secondary_open_tabs,
            session.secondary_active_tab_idx,
            false,
        );

        self.editor.active_idx = active;
        self.editor.tabs = tabs;

        if secondary.is_empty() {
            self.editor.secondary_tabs.clear();
            self.editor.is_split = false;
            self.editor.split_horizontal = false;
            self.editor.active_secondary_idx = None;
            self.editor.active_pane = 0;
        } else {
            self.editor.is_split = session.is_split_editor;
            self.editor.split_horizontal = session.split_horizontal;
            self.editor.active_secondary_idx = active_secondary;
            self.editor.secondary_tabs = secondary;
        }
    }

    fn restore_session_layout(&mut self, session: &WorkspaceSession) {
        self.layout.left_open = session.left_sidebar_open;
        self.layout.right_open = session.right_sidebar_open;
        self.layout.iphone_open = session.iphone_preview_open;
        self.layout.bottom_open = session.bottom_panel_open;
        self.layout.sidebar_width = session.sidebar_width.clamp(160.0, 700.0);
        self.layout.right_sidebar_width = session.right_sidebar_width.clamp(220.0, 800.0);
        self.layout.iphone_width = session.iphone_preview_width.clamp(280.0, 700.0);
        self.layout.bottom_height = session.bottom_panel_height.max(100.0);
        self.vision_chat_enabled = session.vision_chat_enabled;
        self.layout.activity = if session.active_activity == ActivityTab::Settings {
            ActivityTab::Explorer
        } else {
            session.active_activity
        };
        self.layout.right_tab = session.active_right_tab;
        self.layout.bottom_tab = session.active_bottom_tab;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn restore_session_keeps_the_selected_tab_and_clamps_saved_positions() {
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("first.txt");
        let selected = directory.path().join("selected.txt");
        let third = directory.path().join("third.txt");
        std::fs::write(&first, "first").unwrap();
        std::fs::write(&selected, "line\n月🙂").unwrap();
        std::fs::write(&third, "third").unwrap();
        let path = directory.path().join("session.json");
        let contents = json!({
            "open_tabs": [
                { "path": first },
                { "path": directory.path().join("missing.txt") },
                { "path": selected, "cursor_row": 100, "cursor_col": 99, "scroll_row": 80, "is_pinned": true },
                { "path": third },
            ],
            "active_tab_idx": 2
        });
        std::fs::write(&path, contents.to_string()).unwrap();

        let mut state = HadesNativeState::new();
        assert!(state.load_session_from(&path));
        assert_eq!(state.editor.tabs.len(), 3);
        assert_eq!(state.editor.active_idx, Some(1));
        let active = &state.editor.tabs[1];
        assert_eq!(active.path, selected.to_string_lossy());
        assert_eq!(
            (active.cursor_row, active.cursor_col, active.scroll_row),
            (1, 2, 1)
        );
        assert_eq!(
            (active.model.cursor_row(), active.model.cursor_col()),
            (1, 2)
        );
        assert!(active.is_pinned);
    }

    #[test]
    fn session_save_can_replace_an_existing_snapshot() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.json");
        let mut state = HadesNativeState::new();
        state.layout.sidebar_width = 275.0;
        state.layout.right_sidebar_width = 280.0;
        state.layout.iphone_width = 300.0;
        state.save_session_to(&path);
        state.layout.sidebar_width = 325.0;
        state.save_session_to(&path);
        let mut restored = HadesNativeState::new();
        assert!(restored.load_session_from(&path));
        assert_eq!(restored.layout.sidebar_width, 325.0);
        assert_eq!(restored.layout.right_sidebar_width, 280.0);
        assert_eq!(restored.layout.iphone_width, 300.0);
        assert_eq!(directory.path().read_dir().unwrap().count(), 1);
    }
}
