use super::*;

impl HadesNativeState {
    pub fn new() -> Self {
        Self::with_initial_path(None)
    }

    pub fn with_initial_path(initial_path: Option<PathBuf>) -> Self {
        Self::startup(initial_path, None)
    }

    fn startup(initial_path: Option<PathBuf>, session_dir: Option<PathBuf>) -> Self {
        let initial_path = initial_path
            .and_then(|path| std::path::absolute(path).ok())
            .filter(|path| path.is_file() || path.is_dir());
        let resolved_root = resolve_workspace_root(initial_path.as_deref());
        let has_workspace = resolved_root.is_some();
        let root = resolved_root.unwrap_or_default();
        let restored_messages = if has_workspace && root.is_dir() {
            Self::load_persisted_kortex_messages(&root)
        } else {
            Vec::new()
        };
        let (models, default_model) = ModelState::detect(&root);
        let mut state = Self::assemble(
            models,
            default_model,
            restored_messages,
            has_workspace,
            root,
        );
        state.session_dir = session_dir;
        state.vsx.language_services.active_ext_host =
            Some(native_ext::language_host(&state.lang.ext_host));
        // git status is refreshed asynchronously by HadesAppView::new so startup
        // never blocks the UI thread on git subprocesses.
        state.load_persisted_state();
        state.open_launch_target(initial_path.as_deref());
        state
    }

    /// Build the state with every sub-state at its startup value; nothing is
    /// loaded from disk here beyond what each constructor needs.
    fn assemble(
        models: ModelState,
        default_model: String,
        restored_messages: Vec<ChatMessage>,
        has_workspace: bool,
        root: PathBuf,
    ) -> Self {
        Self {
            services: None,
            theme: Theme::cursor_dark(),
            session_dir: None,
            layout: LayoutState::default(),
            devices: DeviceState::default(),
            visual: Default::default(),
            re: Default::default(),
            editor: EditorState::default(),
            find: FindState::default(),

            // Steering Rules & Hooks (loaded from real workspace rule files)
            global_rules: load_global_rules(&root, has_workspace),
            agent_hooks: Vec::new(),

            // Specs & Spec-to-Code
            specs_prompt: String::new(),
            specs_projects: Vec::new(),
            active_specs_project_idx: None,

            // Kortex Services (populated from live index stats)
            inference: InferenceState::new(default_model),
            models,
            chat: ChatState::new(restored_messages),
            acp: Default::default(),
            usage: usage_stats::UsageStats::default(),
            automation: AutomationState::default(),
            update_available: None,
            update_url: None,
            whiteboard: WhiteboardState::default(),
            agent_profiles: agent_profiles::builtins(),
            active_profile: String::new(),
            build_studio: crate::panels::build_studio::BuildStudioFields::default(),
            remote: crate::panels::remote::RemoteState::default(),
            trajectory: TrajectoryState::default(),
            craft: Default::default(),
            workspace: WorkspaceState::new(has_workspace, root.clone()),
            search: crate::panels::SearchState::default(),
            scm: crate::panels::ScmState::default(),
            problems: crate::panels::ProblemsState::default(),
            output: crate::panels::OutputState::default(),
            debug: crate::panels::DebugState::default(),
            test_explorer: crate::panels::TestExplorerState::default(),
            markdown_preview: crate::panels::MarkdownPreviewState::default(),
            run_configs: if has_workspace {
                crate::panels::RunConfigsState::new(&root)
            } else {
                crate::panels::RunConfigsState::default()
            },
            ports: crate::panels::PortsState::default(),
            jobs: crate::panels::JobsState::default(),
            debug_console: crate::panels::DebugConsoleState::default(),
            logcat: crate::panels::LogcatState::default(),
            browser: crate::panels::BrowserPanelState::default(),
            vector_search: crate::panels::VectorSearchState::default(),
            mcp_store: {
                let mut m = crate::panels::McpStoreState::default();
                m.load_from_disk();
                m
            },
            outline: crate::panels::OutlineState::default(),
            keybindings: crate::panels::KeybindingsState::new(),
            canvases: if has_workspace {
                load_canvases(&root)
            } else {
                Vec::new()
            },
            text_capture: TextFieldCapture::None,
            pending_tool_permission: None,
            terminal: TerminalState::default(),
            status_message: "Ready".to_string(),

            context_menu: ContextMenuState::default(),
            toast_manager: ToastManager::default(),
            inline_edit: InlineEditState::default(),
            inference_health: crate::ui::InferenceHealthState::default(),
            local_ai: crate::panels::local_ai::LocalAiState::default(),
            settings: SettingsState::default(),
            lang: LanguageState::new(&root),

            vision_chat_enabled: false,

            vsx: {
                let extensions_dir = dirs::home_dir()
                    .map(|h| h.join(".vscodium-rust").join("extensions"))
                    .unwrap_or_else(|| root.join("extensions"));
                crate::editor::vsx::manager::VsxManager::new(extensions_dir)
            },
            extensions_category: 0,
        }
    }

    fn load_persisted_state(&mut self) {
        self.load_preferences();
        self.load_chats();
        self.load_usage();
        self.load_automations();
        self.load_whiteboard();
        self.agent_profiles =
            agent_profiles::load(&agent_profiles::profiles_path(self.session_dir.as_deref()));
    }

    /// A bare launch starts a fresh window. Explicit folders may restore their
    /// own session, and explicit files open directly.
    fn open_launch_target(&mut self, path: Option<&Path>) {
        match path {
            Some(path) if path.is_file() => self.open_file(&path.to_string_lossy()),
            Some(path) => {
                self.load_workspace_session(path);
            }
            None => self.layout.right_open = false,
        }
    }
}

#[cfg(test)]
mod tests;
