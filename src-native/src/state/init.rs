use super::*;

impl HadesNativeState {
    pub fn new() -> Self {
        Self::with_initial_path(None)
    }

    pub fn with_initial_path(initial_path: Option<PathBuf>) -> Self {
        let (resolved_root, has_workspace) = resolve_workspace_root(initial_path.clone());
        let root = resolved_root.unwrap_or_default();
        let mut file_tree = Vec::new();
        if has_workspace && root.is_dir() {
            FileNode::populate_tree(&root, &mut file_tree, 1);
        }
        let recent_workspaces = Self::load_recent_workspaces();

        let restored_messages = if has_workspace && root.is_dir() {
            Self::load_persisted_kortex_messages(&root)
        } else {
            Vec::new()
        };
        let active_messages = restored_messages;

        let initial_thread = AgentThread {
            id: "thread-1".to_string(),
            title: "Chat 1".to_string(),
            created_at: "Just now".to_string(),
            messages: active_messages.clone(),
            ..Default::default()
        };

        let terminal_lines: Vec<String> = Vec::new();

        // Zero-lag startup: PTY and local AI services stay dormant until explicitly started
        let pty: Option<Arc<crate::terminal_pty::NativePtySession>> = None;
        let terminal_sessions: Vec<Arc<crate::terminal_pty::NativePtySession>> = Vec::new();

        // Model list is built from what this machine actually has: GGUFs found on
        // disk, plus one entry per cloud provider whose API key is present.
        let anthropic_api_key = Self::read_initial_api_key("anthropic", "ANTHROPIC_API_KEY");
        let openai_api_key = Self::read_initial_api_key("openai", "OPENAI_API_KEY");
        let gemini_api_key = Self::read_initial_api_key("google", "GEMINI_API_KEY");
        let deepseek_api_key = Self::read_initial_api_key("deepseek", "DEEPSEEK_API_KEY");
        let modelscope_api_key = Self::read_initial_api_key("modelscope", "MODELSCOPE_API_KEY");

        // Model list is built from what this machine actually has: GGUFs found on
        // disk across Linux, macOS, and Windows, plus keyed cloud providers.
        let local_models = Self::scan_local_gguf_models(&root);
        let default_model = local_models
            .iter()
            .find(|m| m.to_lowercase().contains("escha"))
            .or_else(|| local_models.iter().find(|m| m.to_lowercase().contains("tartarus")))
            .or_else(|| local_models.first())
            .cloned()
            .or_else(|| {
                if !anthropic_api_key.trim().is_empty() {
                    Some("Claude (Anthropic API)".to_string())
                } else if !openai_api_key.trim().is_empty() {
                    Some("GPT (OpenAI API)".to_string())
                } else if !gemini_api_key.trim().is_empty() {
                    Some("Gemini (Google AI API)".to_string())
                } else if !deepseek_api_key.trim().is_empty() {
                    Some("DeepSeek V3 (DeepSeek API)".to_string())
                } else if !modelscope_api_key.trim().is_empty() {
                    Some("Qwen (ModelScope API)".to_string())
                } else {
                    None
                }
            })
            .unwrap_or_default();
        let mut available_models = local_models;
        for (label, key) in [
            ("Claude (Anthropic API)", &anthropic_api_key),
            ("GPT (OpenAI API)", &openai_api_key),
            ("Gemini (Google AI API)", &gemini_api_key),
            ("DeepSeek V3 (DeepSeek API)", &deepseek_api_key),
            ("Qwen (ModelScope API)", &modelscope_api_key),
        ] {
            if !key.trim().is_empty() {
                available_models.push(label.to_string());
            }
        }

        let mut state = Self {
            services: None,
            theme: Theme::cursor_dark(),
            session_dir: None,
            layout: LayoutState {
                left_open: true,
                right_open: true,
                iphone_open: false,
                bottom_open: false,
                activity: ActivityTab::Explorer,
                right_tab: RightSidebarTab::AgentChat,
                bottom_tab: BottomPanelTab::Terminal,
                emulator_subtab: EmulatorSubTab::Device,
                focused: FocusedPanel::Editor,
                sidebar_width: 260.0,
                right_sidebar_width: 360.0,
                iphone_width: 390.0,
                bottom_height: 240.0,
                resizing_sidebar: false,
                resizing_right: false,
                resizing_iphone: false,
                resizing_bottom: false,
            },
            devices: DeviceState {
                android_avds: Vec::new(),
                android_avds_loaded: false,
                selected_avd: String::new(),
                mobile_build: MobileBuildState::default(),
                vphone_label: String::new(),
                vphone_pairing_draft: String::new(),
                cua_probe: None,
            },
            editor: EditorState {
                tabs: Vec::new(),
                active_idx: None,
                is_split: false,
                active_pane: 0,
                secondary_tabs: Vec::new(),
                active_secondary_idx: None,
                split_ratio: 0.5,
                split_horizontal: false,
            },

            // Editor Find Bar
            find: FindState {
                open: false,
                query: String::new(),
                match_count: 0,
                case_sensitive: false,
                regex: false,
                whole_word: false,
                replace: String::new(),
                replace_mode: false,
            },

            // Steering Rules & Hooks (loaded from real workspace rule files)
            global_rules: load_global_rules(&root, has_workspace),
            agent_hooks: Vec::new(),

            // Specs & Spec-to-Code
            specs_prompt: String::new(),
            specs_projects: Vec::new(),
            active_specs_project_idx: None,

            // Kortex Services (populated from live index stats)
            inference: InferenceState {
                chunks_indexed: 0,
                indexing_status: "Idle".to_string(),
                kv_running: false,
                backend: "kortex".to_string(),
                server_running: false,
                server_pid: None,
                selected_model: default_model.clone(),
                claude_code_cli: true,
                route_via: "Auto (Kortex proxy if running)".to_string(),
                openai_url: "http://127.0.0.1:8000/v1".to_string(),
                model_picker_open: false,
                route_dropdown_open: false,
            },

            // Inference Backend & Engine Runtime

            models: ModelState {
                agent_mode: "Agent".to_string(),
                agent_model: default_model,
                available: available_models,
                anthropic_key: anthropic_api_key,
                openai_key: openai_api_key,
                gemini_key: gemini_api_key,
                deepseek_key: deepseek_api_key,
                modelscope_key: modelscope_api_key,
                byok: std::collections::HashMap::new(),
                byok_loading: false,
                byok_error: String::new(),
                provider: None,
            },
            chat: ChatState {
                composer: String::new(),
                messages: active_messages,
                thinking: false,
                turn: Arc::new(Mutex::new(AiTurnState::default())),
                threads: vec![initial_thread],
                active_thread: 0,
                dirty: false,
                saved_at: None,
                history_query: String::new(),
                show_archived: false,
                slash_selected: 0,
                yolo: true,
                continuous: false,
                model_picker_open: false,
                mode_picker_open: false,
                expanded_thoughts: std::collections::HashSet::new(),
                live_thought_expanded: false,
                copied_msg_idx: None,
                revealed: None,
                editing_msg_idx: None,
                edit_msg_input: String::new(),
                thinking_start: None,
                current_thought: None,
                reasoning_active: false,
                proposals: Vec::new(),
            },
            acp: Default::default(),
            usage: usage_stats::UsageStats::default(),
            automation: AutomationState {
                list: Vec::new(),
                draft_name: String::new(),
                draft_prompt: String::new(),
                draft_schedule: String::from("daily 09:00"),
                draft_error: None,
                checked_at: None,
            },
            update_available: None,
            update_url: None,
            whiteboard: WhiteboardState {
                board: Default::default(),
                color: 0xe6e7e9,
                width: 0.009,
                drawing: false,
            },
            agent_profiles: agent_profiles::builtins(),
            active_profile: String::new(),
            build_studio: crate::panels::build_studio::BuildStudioFields::default(),
            remote: crate::panels::remote::RemoteState::default(),
            trajectory: TrajectoryState {
                filter: String::new(),
                failures_only: false,
                expanded: std::collections::HashSet::new(),
            },
            workspace: WorkspaceState {
                is_open: has_workspace,
                root: root.clone(),
                recent: recent_workspaces,
                tree: file_tree,
                explorer_create: None,
                is_reloading: false,
                reloading_message: None,
                trusted: true,
                trust_dismissed: false,
            },
            search: crate::panels::SearchState::default(),
            scm: crate::panels::ScmState::default(),
            problems: crate::panels::ProblemsState::default(),
            output: crate::panels::OutputState::default(),
            debug: crate::panels::DebugState::default(),
            test_explorer: crate::panels::TestExplorerState::default(),
            markdown_preview: crate::panels::MarkdownPreviewState::default(),
            run_configs: crate::panels::RunConfigsState::new(&root),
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
            canvases: load_canvases(&root),
            text_capture: TextFieldCapture::None,
            pending_tool_permission: None,
            terminal: TerminalState {
                lines: terminal_lines,
                input: String::new(),
                input_caret: 0,
                active_prompt: String::new(),
                spans: Vec::new(),
                synced_revision: 0,
                pty: pty,
                sessions: terminal_sessions,
                active_idx: 0,
                blocks: Vec::new(),
                history: Vec::new(),
                history_idx: None,
                warp_mode: false,
                preferred_shell: if cfg!(windows) {
                    if ::engine::domain::workspace::ide_shell::resolve_git_bash_exe().is_some() {
                        "bash".to_string()
                    } else {
                        "powershell".to_string()
                    }
                } else {
                    std::env::var("SHELL")
                        .ok()
                        .map(|s| {
                            if s.contains("zsh") {
                                "zsh".to_string()
                            } else if s.contains("fish") {
                                "fish".to_string()
                            } else {
                                "bash".to_string()
                            }
                        })
                        .unwrap_or_else(|| "bash".to_string())
                },
                cwd: std::path::PathBuf::new(),
                filter_query: String::new(),
                show_filter: false,
                shell: crate::terminal_sh::HadesShell::new(),
            },
            status_message: "Ready".to_string(),

            context_menu: ContextMenuState::default(),
            toast_manager: ToastManager::default(),
            inline_edit: InlineEditState::default(),
            inference_health: crate::ui::InferenceHealthState::default(),
            local_ai: crate::panels::local_ai::LocalAiState::default(),
            settings: SettingsState {
                category: 0,
                item: 0,
                search: String::new(),
                tab_size: 4,
                format_on_save: true,
                agent_temperature: 0.2,
                agent_reasoning_budget: 4096,
                block_outbound_network: false,
                require_plan_approval: true,
                apex_engine_models: std::collections::HashMap::new(),
                show_welcome_on_startup: default_show_welcome(),
                auto_save: AutoSaveMode::Off,
                auto_save_dirty_since_ms: None,
                inlay_hints_enabled: true,
                theme_name: "Cursor Dark".to_string(),
                font_size: 14,
                line_numbers: true,
                telemetry: false,
                default_shell: "PowerShell".to_string(),
                auto_approve_terminal: false,
                auto_approve_file_write: true,
                reasoning_effort: "High".to_string(),
            },
            lang: LanguageState {
                lsp: Arc::new(Mutex::new(crate::editor::engine::lsp::LspManager::new(root.clone()))),
                ext_host: Arc::new(Mutex::new(crate::editor::engine::vsx::ext_host::ExtHostBridge::spawn(&root))),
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
            },

            vision_chat_enabled: false,


            vsx: {
                let extensions_dir = dirs::home_dir()
                    .map(|h| h.join(".vscodium-rust").join("extensions"))
                    .unwrap_or_else(|| root.join("extensions"));
                crate::editor::vsx::manager::VsxManager::new(extensions_dir)
            },
            extensions_category: 0,
        };
        state.vsx.language_services.active_ext_host = Some(state.lang.ext_host.clone());

        // git status is refreshed asynchronously by HadesAppView::new so startup
        // never blocks the UI thread on git subprocesses.

        state.load_preferences();
        state.load_chats();
        state.load_usage();
        state.load_automations();
        state.load_whiteboard();
        state.agent_profiles =
            agent_profiles::load(&agent_profiles::profiles_path(state.session_dir.as_deref()));
        let mut opened_initial_file = false;
        if let Some(ref p) = initial_path {
            if p.is_file() {
                state.open_file(&p.to_string_lossy());
                opened_initial_file = true;
            }
        }
        if !opened_initial_file {
            let restored = state.load_session();
            if !restored && state.workspace.is_open && state.workspace.root.join("src-native").exists() {
                let main_rs = state.workspace.root.join("src-native").join("src").join("main.rs");
                if main_rs.exists() {
                    state.open_file(&main_rs.to_string_lossy());
                }
            }
        }
        state
    }
}
