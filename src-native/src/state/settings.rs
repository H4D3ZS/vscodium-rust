use super::*;

#[derive(Clone)]
pub struct SettingsState {
    pub category: usize,
    pub item: usize,
    pub search: String,
    pub tab_size: usize,
    pub format_on_save: bool,
    /// Agent sampling temperature — sent on every AiRequest (real setting,
    /// no longer hardcoded per mode).
    pub agent_temperature: f32,
    /// Reasoning / output token budget — sent as AiRequest.reasoning_budget.
    pub agent_reasoning_budget: u32,
    /// Security policy: force every AI request onto a localhost backend,
    /// regardless of provider hints or BYOK selections.
    pub block_outbound_network: bool,
    /// Auto mode asks once after untrusted content before a dangerous tool.
    pub auto_mode_taint_guard: bool,
    /// When true, agent turns carry a system directive to produce an
    /// implementation plan and wait for explicit user approval before edits.
    pub require_plan_approval: bool,
    /// Per-engine APEX model overrides (engine key → model id), applied to
    /// the backend orchestrator on startup and on change.
    pub apex_engine_models: std::collections::HashMap<String, String>,
    /// When false, an empty workspace shows the editor instead of the welcome screen.
    pub show_welcome_on_startup: bool,
    /// When false (default), the activity bar and the right panel show only the
    /// core VS Code-style set; the rest is revealed by the "Explore more" toggle.
    pub advanced_mode: bool,
    /// Auto-save policy; when `AfterDelay`, the active tab saves ~1s after it
    /// became dirty. `auto_save_dirty_since_ms` tracks the first dirty tick.
    pub auto_save: AutoSaveMode,
    pub auto_save_dirty_since_ms: Option<u64>,
    pub inlay_hints_enabled: bool,
    pub theme_name: String,
    pub font_size: usize,
    pub line_numbers: bool,
    pub telemetry: bool,
    pub default_shell: String,
    pub auto_approve_terminal: bool,
    pub auto_approve_file_write: bool,
    pub reasoning_effort: String,
}

impl HadesNativeState {
    pub(crate) fn profiles_path(&self) -> PathBuf {
        agent_profiles::profiles_path(self.session_dir.as_deref())
    }

    /// Apply a saved profile to the live agent settings.
    pub fn apply_agent_profile(&mut self, name: &str) {
        let Some(p) = self.agent_profiles.iter().find(|p| p.name == name).cloned() else {
            return;
        };
        self.models.agent_mode = p.mode.clone();
        if !p.model.is_empty() {
            self.models.agent_model = p.model.clone();
        }
        self.settings.agent_temperature = p.temperature;
        self.settings.reasoning_effort = p.reasoning_effort.clone();
        self.chat.yolo = p.auto_approve;
        self.active_profile = p.name.clone();
        let approval = if p.auto_approve {
            "auto-approve ON"
        } else {
            "tools will ask"
        };
        self.toast_manager
            .push_info(&format!("Profile \"{}\" · {} · {approval}", p.name, p.mode));
    }

    /// Capture the current settings as a new profile.
    pub fn save_profile_from_current(&mut self, base_name: &str) {
        let name = agent_profiles::unique_name(&self.agent_profiles, base_name);
        let profile = agent_profiles::AgentProfile {
            name: name.clone(),
            model: self.models.agent_model.clone(),
            mode: self.models.agent_mode.clone(),
            temperature: self.settings.agent_temperature,
            reasoning_effort: self.settings.reasoning_effort.clone(),
            auto_approve: self.chat.yolo,
            instructions: String::new(),
            builtin: false,
        };
        self.agent_profiles.push(profile);
        agent_profiles::save(&self.profiles_path(), &self.agent_profiles);
        self.active_profile = name.clone();
        self.toast_manager
            .push_success(&format!("Saved profile \"{name}\""));
    }

    /// Delete a user profile. Built-ins are kept — they are the floor.
    pub fn delete_agent_profile(&mut self, name: &str) {
        let Some(idx) = self.agent_profiles.iter().position(|p| p.name == name) else {
            return;
        };
        if self.agent_profiles[idx].builtin {
            self.toast_manager
                .push_warning("Built-in profiles can be edited but not deleted");
            return;
        }
        self.agent_profiles.remove(idx);
        if self.active_profile == name {
            self.active_profile.clear();
        }
        agent_profiles::save(&self.profiles_path(), &self.agent_profiles);
    }

    /// Write a portable settings bundle. Credentials are left out by the
    /// engine, so the file is safe to commit or hand to a colleague.
    pub fn export_settings_bundle(&mut self) {
        use ::engine::domain::workspace::settings_bundle as sb;
        let config_dir = dirs::home_dir()
            .map(|h| h.join(".vscodium-rust"))
            .unwrap_or_else(|| PathBuf::from("."));
        let dest = sb::default_bundle_path();
        match sb::write(&config_dir, &dest, "vscodium-rust") {
            Ok(count) => self.toast_manager.push_success(&format!(
                "Exported {count} settings file(s) to {}",
                dest.display()
            )),
            Err(e) => self
                .toast_manager
                .push_error(&format!("Export failed: {e}")),
        }
    }

    /// Apply a settings bundle, keeping a `.bak` of whatever it replaces.
    ///
    /// The picker blocks, so it runs on a worker thread; the apply is quick and
    /// happens there too, with the outcome reported through the engine log.
    pub fn import_settings_bundle(&mut self) {
        use ::engine::domain::workspace::settings_bundle as sb;
        let config_dir = dirs::home_dir()
            .map(|h| h.join(".vscodium-rust"))
            .unwrap_or_else(|| PathBuf::from("."));
        self.toast_manager
            .push_info("Choose a settings bundle — a restart applies everything");
        std::thread::spawn(move || {
            let Some(src) = rfd::FileDialog::new()
                .set_title("Import settings bundle")
                .add_filter("Settings bundle", &["json"])
                .pick_file()
            else {
                return;
            };
            let outcome = sb::read(&src).and_then(|bundle| sb::import(&config_dir, &bundle));
            // The toast manager belongs to the UI thread, so the result goes
            // through the engine event queue the tick already drains.
            crate::engine_events::notify(match outcome {
                Ok(files) => format!(
                    "Imported {} settings file(s); restart to apply",
                    files.len()
                ),
                Err(e) => format!("Import failed: {e}"),
            });
        });
    }

    pub fn toggle_sticky_scroll(&mut self) {
        self.lang.sticky_scroll.enabled = !self.lang.sticky_scroll.enabled;
        self.save_preferences();
    }

    pub fn toggle_minimap(&mut self) -> bool {
        let res = self.lang.minimap.toggle();
        self.save_preferences();
        res
    }

    pub fn toggle_inlay_hints(&mut self) -> bool {
        self.settings.inlay_hints_enabled = !self.settings.inlay_hints_enabled;
        self.save_preferences();
        self.settings.inlay_hints_enabled
    }

    pub fn set_tab_size(&mut self, size: usize) {
        self.settings.tab_size = size;
        for tab in &mut self.editor.tabs {
            tab.configure_document(size);
        }
        for tab in &mut self.editor.secondary_tabs {
            tab.configure_document(size);
        }
        self.save_preferences();
    }

    pub fn toggle_word_wrap(&mut self) -> bool {
        let mut new_state = true;
        if let Some(tab) = self.active_tab_mut() {
            new_state = tab.model.toggle_word_wrap();
        }
        for tab in &mut self.editor.tabs {
            tab.model.wrap.enabled = new_state;
            if new_state {
                tab.model.wrap.wrap_width = 100;
            }
            tab.model.wrap.recompute(tab.model.buffer.lines());
        }
        for tab in &mut self.editor.secondary_tabs {
            tab.model.wrap.enabled = new_state;
            if new_state {
                tab.model.wrap.wrap_width = 100;
            }
            tab.model.wrap.recompute(tab.model.buffer.lines());
        }
        self.save_preferences();
        new_state
    }

    pub fn toggle_welcome_on_startup(&mut self) -> bool {
        self.settings.show_welcome_on_startup = !self.settings.show_welcome_on_startup;
        self.save_preferences();
        self.settings.show_welcome_on_startup
    }

    /// Flip between the simple (core-only) and advanced (everything) UI, and
    /// persist it. Drives which activity-bar icons and right-panel tabs show.
    pub fn toggle_advanced_mode(&mut self) -> bool {
        self.settings.advanced_mode = !self.settings.advanced_mode;
        self.save_preferences();
        self.settings.advanced_mode
    }

    /// The right-panel tab to actually show: the stored one in advanced mode,
    /// else always Chat, so simple mode never lands on a hidden tool.
    pub fn effective_right_tab(&self) -> crate::app_state::RightSidebarTab {
        if self.settings.advanced_mode {
            self.layout.right_tab
        } else {
            crate::app_state::RightSidebarTab::AgentChat
        }
    }

    pub fn save_preferences(&self) {
        if let Some(home) = dirs::home_dir() {
            let dir = home.join(".vscodium-rust");
            let _ = std::fs::create_dir_all(&dir);
            let prefs = EditorPreferences {
                tab_size: self.settings.tab_size,
                word_wrap: self
                    .active_tab()
                    .map(|t| t.model.wrap.enabled)
                    .unwrap_or(true),
                build_bridge_url: self.build_studio.bridge_url.clone(),
                minimap: self.lang.minimap.enabled,
                bracket_pairs: self.lang.bracket_pairs.colorization_enabled,
                indent_guides: self.lang.bracket_pairs.indent_guides.enabled,
                sticky_scroll: self.lang.sticky_scroll.enabled,
                format_on_save: self.settings.format_on_save,
                inlay_hints: self.settings.inlay_hints_enabled,
                theme: self.settings.theme_name.clone(),
                font_size: self.settings.font_size,
                line_numbers: self.settings.line_numbers,
                telemetry: self.settings.telemetry,
                default_shell: self.settings.default_shell.clone(),
                auto_approve_terminal: self.settings.auto_approve_terminal,
                auto_approve_file_write: self.settings.auto_approve_file_write,
                reasoning_effort: self.settings.reasoning_effort.clone(),
                auto_save: self.settings.auto_save,
                agent_temperature: self.settings.agent_temperature,
                agent_reasoning_budget: self.settings.agent_reasoning_budget,
                block_outbound_network: self.settings.block_outbound_network,
                auto_mode_taint_guard: self.settings.auto_mode_taint_guard,
                require_plan_approval: self.settings.require_plan_approval,
                apex_engine_models: self.settings.apex_engine_models.clone(),
                show_welcome_on_startup: self.settings.show_welcome_on_startup,
                advanced_mode: self.settings.advanced_mode,
            };
            if let Ok(json) = serde_json::to_string_pretty(&prefs) {
                let _ = std::fs::write(dir.join("settings.json"), json);
            }
        }
    }

    pub fn set_theme(&mut self, theme_name: &str) {
        match crate::theme::Theme::resolve(theme_name, &self.vsx.themes) {
            Ok(theme) => {
                self.settings.theme_name = theme_name.into();
                self.theme = theme;
                self.save_preferences();
            }
            Err(error) => self
                .toast_manager
                .push_warning(&format!("Could not apply theme: {error}")),
        }
    }

    fn apply_saved_theme(&mut self) {
        self.theme = crate::theme::Theme::resolve(&self.settings.theme_name, &self.vsx.themes)
            .unwrap_or_default();
    }

    pub(crate) fn refresh_extension_contributions(&mut self) {
        self.vsx.refresh_contributions();
        self.apply_saved_theme();
    }

    pub(crate) fn uninstall_legacy_extension(&mut self, id: &str) -> anyhow::Result<()> {
        self.vsx.uninstall_extension(id)?;
        self.apply_saved_theme();
        Ok(())
    }

    pub fn load_preferences(&mut self) {
        if let Some(home) = dirs::home_dir() {
            let file = home.join(".vscodium-rust").join("settings.json");
            if let Ok(content) = std::fs::read_to_string(file) {
                if let Ok(prefs) = serde_json::from_str::<EditorPreferences>(&content) {
                    self.settings.tab_size = prefs.tab_size;
                    self.lang.minimap.enabled = prefs.minimap;
                    self.lang.bracket_pairs.colorization_enabled = prefs.bracket_pairs;
                    self.lang.bracket_pairs.indent_guides.enabled = prefs.indent_guides;
                    self.lang.sticky_scroll.enabled = prefs.sticky_scroll;
                    self.settings.format_on_save = prefs.format_on_save;
                    self.settings.inlay_hints_enabled = prefs.inlay_hints;
                    self.settings.theme_name = prefs.theme.clone();
                    self.apply_saved_theme();
                    self.settings.font_size = prefs.font_size;
                    self.settings.line_numbers = prefs.line_numbers;
                    self.settings.telemetry = prefs.telemetry;
                    self.settings.default_shell = prefs.default_shell.clone();
                    self.settings.auto_approve_terminal = prefs.auto_approve_terminal;
                    self.settings.auto_approve_file_write = prefs.auto_approve_file_write;
                    self.settings.reasoning_effort = prefs.reasoning_effort.clone();
                    self.settings.auto_save = prefs.auto_save;
                    self.settings.agent_temperature = prefs.agent_temperature;
                    self.settings.agent_reasoning_budget = prefs.agent_reasoning_budget;
                    self.settings.block_outbound_network = prefs.block_outbound_network;
                    self.settings.auto_mode_taint_guard = prefs.auto_mode_taint_guard;
                    self.settings.require_plan_approval = prefs.require_plan_approval;
                    self.settings.apex_engine_models = prefs.apex_engine_models;
                    self.settings.show_welcome_on_startup = prefs.show_welcome_on_startup;
                    self.settings.advanced_mode = prefs.advanced_mode;
                    if !prefs.build_bridge_url.is_empty() {
                        self.build_studio.bridge_url = prefs.build_bridge_url.clone();
                    }
                    for tab in &mut self.editor.tabs {
                        tab.configure_document(prefs.tab_size);
                        tab.model.wrap.enabled = prefs.word_wrap;
                        if prefs.word_wrap {
                            tab.model.wrap.wrap_width = 100;
                        }
                        tab.model.wrap.recompute(tab.model.buffer.lines());
                    }
                    for tab in &mut self.editor.secondary_tabs {
                        tab.configure_document(prefs.tab_size);
                        tab.model.wrap.enabled = prefs.word_wrap;
                        if prefs.word_wrap {
                            tab.model.wrap.wrap_width = 100;
                        }
                        tab.model.wrap.recompute(tab.model.buffer.lines());
                    }
                }
            }
        }
    }
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            category: 0,
            item: 0,
            search: String::new(),
            tab_size: 4,
            format_on_save: true,
            agent_temperature: 0.2,
            agent_reasoning_budget: 4096,
            block_outbound_network: false,
            auto_mode_taint_guard: true,
            require_plan_approval: true,
            apex_engine_models: std::collections::HashMap::new(),
            show_welcome_on_startup: default_show_welcome(),
            advanced_mode: false,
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
        }
    }
}
