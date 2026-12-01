use super::*;

#[derive(Clone)]
pub struct WorkspaceState {
    // File tree & Workspace
    pub is_open: bool,
    pub root: PathBuf,
    pub recent: Vec<PathBuf>,
    pub tree: Vec<FileNode>,
    pub explorer_create: Option<ExplorerCreateState>,
    pub is_reloading: bool,
    pub reloading_message: Option<String>,
    // Security & Trust
    pub trusted: bool,
    pub trust_dismissed: bool,
    /// Live file watcher for `root`; replaced or dropped on workspace switch.
    pub watcher: Option<Arc<crate::domain::fs_watcher::FsWatcher>>,
    /// Explorer drag-and-drop awaiting the user's confirmation: (source, destination folder).
    pub pending_move: Option<(PathBuf, PathBuf)>,
}

impl HadesNativeState {
    pub fn workspace_display_name(&self) -> String {
        if !self.workspace.is_open || self.workspace.root.as_os_str().is_empty() {
            "NO FOLDER OPENED".to_string()
        } else {
            self.workspace
                .root
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| self.workspace.root.to_string_lossy().to_string())
        }
    }

    pub fn load_recent_workspaces() -> Vec<PathBuf> {
        if let Some(home) = dirs::home_dir() {
            let file = home.join(".vscodium-rust").join("recent_workspaces.json");
            if let Ok(data) = std::fs::read_to_string(&file) {
                if let Ok(list) = serde_json::from_str::<Vec<PathBuf>>(&data) {
                    return list.into_iter().filter(|p| p.is_dir()).collect();
                }
            }
        }
        Vec::new()
    }

    pub fn add_recent_workspace(&mut self, path: &Path) {
        let p = path.to_path_buf();
        self.workspace.recent.retain(|existing| existing != &p);
        self.workspace.recent.insert(0, p);
        if self.workspace.recent.len() > 10 {
            self.workspace.recent.truncate(10);
        }
        let dir = self.session_dir.clone().unwrap_or_else(|| {
            dirs::home_dir()
                .map(|h| h.join(".vscodium-rust"))
                .unwrap_or_default()
        });
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("recent_workspaces.json");
        if let Ok(json) = serde_json::to_string_pretty(&self.workspace.recent) {
            let _ = std::fs::write(file, json);
        }
    }

    pub fn populate_tree(dir: &Path, out: &mut Vec<FileNode>, depth_limit: usize) {
        FileNode::populate_tree(dir, out, depth_limit);
    }

    /// Detect which cross-platform mobile framework the current workspace is,
    /// for the mobile Build panel. Cheap (reads a few manifest files).
    pub fn refresh_mobile_framework(&mut self) {
        self.devices.mobile_build.detected = if self.workspace.is_open {
            ::engine::domain::mobile::frameworks::detect(&self.workspace.root).map(|p| {
                let fw = p.framework.display_name();
                match p.app_name {
                    Some(name) => format!("{fw} · {name}"),
                    None => fw.to_string(),
                }
            })
        } else {
            None
        };
    }

    pub fn refresh_file_tree(&mut self) {
        if !self.workspace.is_open || !self.workspace.root.is_dir() {
            self.workspace.tree.clear();
            return;
        }
        let root = self.workspace.root.clone();
        let mut tree = Vec::new();
        FileNode::populate_tree(&root, &mut tree, 1);
        self.workspace.tree = tree;
    }

    pub fn open_workspace(&mut self, path: PathBuf) {
        if path.is_dir() {
            // 1. If currently in a valid workspace, save its session state first
            if self.workspace.is_open && self.workspace.root.is_dir() {
                self.save_workspace_session(&self.workspace.root.clone());
            }

            self.workspace.is_reloading = true;
            let folder_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("folder")
                .to_string();
            self.workspace.reloading_message = Some(format!("Loading workspace: {folder_name}"));

            // 2. Switch workspace root
            self.workspace.is_open = true;
            self.workspace.root = path.clone();
            self.add_recent_workspace(&path);
            self.refresh_file_tree();
            self.restart_watcher();

            // Point the shared AI engine at this folder
            self.sync_engine_root(path.clone());
            // NOTE: git status is refreshed asynchronously by the HadesAppView
            // wrapper (app.rs) so the UI thread never blocks on git subprocesses
            // while opening a workspace.
            self.run_configs.reload(&path);
            self.refresh_canvases();
            self.refresh_mobile_framework();

            // Re-instantiate LSP Manager for the new workspace root
            self.lang.lsp = Arc::new(Mutex::new(crate::editor::engine::lsp::LspManager::new(
                path.clone(),
            )));

            // Reload native extensions for the new workspace root
            self.lang.ext_host = super::native_ext::new_manager(&path);
            self.vsx.language_services.active_ext_host =
                Some(super::native_ext::language_host(&self.lang.ext_host));

            // Reset terminals for the new workspace root
            self.terminal.sessions.clear();
            self.terminal.pty = None;
            self.terminal.active_idx = 0;
            self.terminal.lines.clear();
            self.terminal.clear_blocks();
            self.spawn_terminal(None);

            // Clear search query and results
            self.search = crate::panels::SearchState::default();

            // 3. Try to restore saved workspace session
            let restored = self.load_workspace_session(&path);
            if !restored {
                self.editor.tabs.clear();
                self.editor.active_idx = None;
                self.editor.secondary_tabs.clear();
                self.editor.active_secondary_idx = None;
                self.editor.is_split = false;
            }

            self.toast_manager
                .push_info(&format!("Opened folder: {}", self.workspace.root.display()));

            // 4. Save to both per-workspace storage and active session
            self.save_session();
        }
    }

    /// Close the currently open workspace folder (VS Code File > Close Folder).
    /// Saves the leaving workspace session, resets file tree, tabs, terminal,
    /// SCM, and restores the pristine no-workspace workbench state.
    pub fn close_workspace(&mut self) {
        if self.workspace.is_open && self.workspace.root.is_dir() {
            self.save_workspace_session(&self.workspace.root.clone());
        }

        self.workspace.is_reloading = true;
        self.workspace.reloading_message = Some("Closing folder...".to_string());

        self.workspace.is_open = false;
        self.workspace.root = PathBuf::default();
        self.workspace.tree.clear();
        self.stop_watcher();
        self.editor.tabs.clear();
        self.editor.active_idx = None;
        self.editor.secondary_tabs.clear();
        self.editor.active_secondary_idx = None;
        self.editor.is_split = false;
        self.scm.refresh(&PathBuf::default());
        self.run_configs = crate::panels::RunConfigsState::default();
        self.canvases.clear();
        self.search = crate::panels::SearchState::default();

        let home = self.workspace_or_home();
        self.lang.lsp = Arc::new(Mutex::new(crate::editor::engine::lsp::LspManager::new(
            home.clone(),
        )));
        self.lang.ext_host = super::native_ext::new_manager(&home);
        self.vsx.language_services.active_ext_host =
            Some(super::native_ext::language_host(&self.lang.ext_host));

        self.terminal.sessions.clear();
        self.terminal.pty = None;
        self.terminal.active_idx = 0;
        self.terminal.lines.clear();
        self.terminal.clear_blocks();
        if home.is_dir() {
            self.spawn_terminal(None);
        }

        self.sync_engine_root(PathBuf::default());
        self.save_session();
        self.toast_manager.push_info("Folder closed");
    }

    /// Reload the current workspace state (VS Code-style reload window).
    /// Refreshes the file tree, SCM git status, launch/task configs, canvases,
    /// language services, and re-reads open files from disk.
    pub fn reload_workspace(&mut self) {
        if !self.workspace.is_open || !self.workspace.root.is_dir() {
            self.toast_manager
                .push_warning("No workspace folder is currently open to reload");
            return;
        }
        let root = self.workspace.root.clone();
        let display = self.workspace_display_name();
        self.workspace.is_reloading = true;
        self.workspace.reloading_message = Some(format!("Reloading workspace: {display}"));

        self.refresh_file_tree();
        // git status refreshed asynchronously by the app.rs wrapper (see
        // open_workspace note) to keep the UI thread responsive.
        self.run_configs.reload(&root);
        self.refresh_canvases();

        // Refresh LSP & ExtHost
        self.lang.lsp = Arc::new(Mutex::new(crate::editor::engine::lsp::LspManager::new(
            root.clone(),
        )));
        self.lang.ext_host = super::native_ext::new_manager(&root);
        self.vsx.language_services.active_ext_host =
            Some(super::native_ext::language_host(&self.lang.ext_host));

        for tab in &mut self.editor.tabs {
            let p = Path::new(&tab.path);
            if p.exists() {
                if let Ok(content) = std::fs::read_to_string(p) {
                    if !tab.dirty {
                        tab.reload_from_content(content);
                    }
                }
            }
        }
        for tab in &mut self.editor.secondary_tabs {
            let p = Path::new(&tab.path);
            if p.exists() {
                if let Ok(content) = std::fs::read_to_string(p) {
                    if !tab.dirty {
                        tab.reload_from_content(content);
                    }
                }
            }
        }
        self.save_session();
        self.toast_manager
            .push_info(&format!("Reloaded workspace: {display}"));
    }

    /// Point the shared Sentient engine at `root` (folder open / session restore).
    /// Mirrors the webview `set_root_path` wiring so the native shell gets the
    /// same per-project root + `.aim` remount + conversation reset semantics.
    /// No-op when the backend hasn't been created yet — `ensure_services` syncs
    /// it on first creation.
    pub fn sync_engine_root(&mut self, root: PathBuf) {
        if let Some(svc) = self.services.as_ref() {
            let engine = svc.state.ai.engine.clone();
            engine.set_root_path(root);
        }
    }

    /// Base directory for creating new files/folders: the open workspace when
    /// present, otherwise the user's home dir. Never the CWD — creating into
    /// `PathBuf::default()` silently lands files in the app's launch directory
    /// where the explorer can't show them.
    pub fn workspace_or_home(&self) -> PathBuf {
        if self.workspace.is_open && self.workspace.root.is_dir() {
            self.workspace.root.clone()
        } else {
            dirs::home_dir().unwrap_or_default()
        }
    }

    pub fn create_new_file(&mut self, relative_name: &str) {
        let full_path = self.workspace_or_home().join(relative_name);
        if !full_path.exists() {
            let _ = std::fs::write(&full_path, "");
        }
        self.refresh_file_tree();
        self.open_file(&full_path.to_string_lossy());
    }

    pub fn create_new_folder(&mut self, relative_name: &str) {
        let full_path = self.workspace_or_home().join(relative_name);
        if !full_path.exists() {
            let _ = std::fs::create_dir_all(&full_path);
        }
        self.refresh_file_tree();
    }

    pub fn trust_workspace(&mut self) {
        self.workspace.trusted = true;
        self.workspace.trust_dismissed = true;
        self.status_message = "Workspace trusted. Full features enabled.".to_string();
    }

    pub fn dismiss_workspace_trust(&mut self) {
        self.workspace.trust_dismissed = true;
    }

    /// Resolve a possibly-relative proposal path against the workspace.
    pub fn resolve_workspace_path(&self, path: &str) -> PathBuf {
        let p = PathBuf::from(path);
        if p.is_absolute() {
            p
        } else {
            self.workspace.root.join(p)
        }
    }

    pub fn toggle_folder(&mut self, path: &str) {
        FileNode::toggle_in_nodes(&mut self.workspace.tree, path);
    }

    /// Re-read the AVD list from the Android SDK emulator binary.
    pub fn refresh_android_avds(&mut self) {
        let mut cmd = std::process::Command::new("emulator");
        cmd.arg("-list-avds");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let avds = match cmd.output() {
            Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect::<Vec<String>>(),
            _ => Vec::new(),
        };
        if self.devices.selected_avd.is_empty() || !avds.contains(&self.devices.selected_avd) {
            self.devices.selected_avd = avds.first().cloned().unwrap_or_default();
        }
        self.devices.android_avds = avds;
        self.devices.android_avds_loaded = true;
    }
}

impl WorkspaceState {
    pub fn new(is_open: bool, root: PathBuf) -> Self {
        let mut tree = Vec::new();
        if is_open && root.is_dir() {
            FileNode::populate_tree(&root, &mut tree, 1);
        }
        Self {
            is_open,
            root,
            recent: HadesNativeState::load_recent_workspaces(),
            tree,
            explorer_create: None,
            is_reloading: false,
            reloading_message: None,
            trusted: true,
            trust_dismissed: false,
            watcher: None,
            pending_move: None,
        }
    }
}
