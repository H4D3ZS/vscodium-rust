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
    /// When true, agent turns carry a system directive to produce an
    /// implementation plan and wait for explicit user approval before edits.
    pub require_plan_approval: bool,
    /// Per-engine APEX model overrides (engine key → model id), applied to
    /// the backend orchestrator on startup and on change.
    pub apex_engine_models: std::collections::HashMap<String, String>,
    /// When false, an empty workspace shows the editor instead of the welcome screen.
    pub show_welcome_on_startup: bool,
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
        let approval = if p.auto_approve { "auto-approve ON" } else { "tools will ask" };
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
        self.toast_manager.push_success(&format!("Saved profile \"{name}\""));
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
            Err(e) => self.toast_manager.push_error(&format!("Export failed: {e}")),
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
                Ok(files) => format!("Imported {} settings file(s); restart to apply", files.len()),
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
            tab.model.tab_size = size;
        }
        for tab in &mut self.editor.secondary_tabs {
            tab.model.tab_size = size;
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
                require_plan_approval: self.settings.require_plan_approval,
                apex_engine_models: self.settings.apex_engine_models.clone(),
                show_welcome_on_startup: self.settings.show_welcome_on_startup,
            };
            if let Ok(json) = serde_json::to_string_pretty(&prefs) {
                let _ = std::fs::write(dir.join("settings.json"), json);
            }
        }
    }

    pub fn set_theme(&mut self, theme_name: &str) {
        self.settings.theme_name = theme_name.to_string();
        self.theme = match theme_name {
            "Tokyo Night" => crate::theme::Theme::tokyo_night(),
            "Obsidian" => crate::theme::Theme::obsidian(),
            _ => crate::theme::Theme::cursor_dark(),
        };
        self.save_preferences();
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
                    self.theme = match self.settings.theme_name.as_str() {
                        "Tokyo Night" => crate::theme::Theme::tokyo_night(),
                        "Obsidian" => crate::theme::Theme::obsidian(),
                        _ => crate::theme::Theme::cursor_dark(),
                    };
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
                    self.settings.require_plan_approval = prefs.require_plan_approval;
                    self.settings.apex_engine_models = prefs.apex_engine_models;
                    self.settings.show_welcome_on_startup = prefs.show_welcome_on_startup;
                    if !prefs.build_bridge_url.is_empty() {
                        self.build_studio.bridge_url = prefs.build_bridge_url.clone();
                    }
                    for tab in &mut self.editor.tabs {
                        tab.model.tab_size = prefs.tab_size;
                        tab.model.wrap.enabled = prefs.word_wrap;
                        if prefs.word_wrap {
                            tab.model.wrap.wrap_width = 100;
                        }
                        tab.model.wrap.recompute(tab.model.buffer.lines());
                    }
                    for tab in &mut self.editor.secondary_tabs {
                        tab.model.tab_size = prefs.tab_size;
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

    /// Route a keystroke into whichever panel text field currently has keyboard
    /// capture. Returns true when the key was consumed.
    pub fn handle_text_capture(&mut self, key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        let target = match self.text_capture {
            TextFieldCapture::None => return false,
            other => other,
        };
        let text = match target {
            TextFieldCapture::BrowserUrl => &mut self.browser.url,
            TextFieldCapture::OutlineFilter => &mut self.outline.filter_query,
            TextFieldCapture::ProblemsFilter => &mut self.problems.search_query,
            TextFieldCapture::KeybindingsFilter => &mut self.keybindings.filter_query,
            TextFieldCapture::TerminalFilter => &mut self.terminal.filter_query,
            TextFieldCapture::TrajectoryFilter => &mut self.trajectory.filter,
            TextFieldCapture::RemoteHost => &mut self.remote.host,
            TextFieldCapture::RemoteUser => &mut self.remote.user,
            TextFieldCapture::RemotePort => &mut self.remote.port,
            TextFieldCapture::RemotePath => &mut self.remote.remote_path,
            TextFieldCapture::RemoteCommand => &mut self.remote.command,
            TextFieldCapture::BuildBridgeUrl => &mut self.build_studio.bridge_url,
            TextFieldCapture::BuildBridgeKey => &mut self.build_studio.api_key,
            TextFieldCapture::BuildPrompt => &mut self.build_studio.prompt,
            TextFieldCapture::HistorySearch => &mut self.chat.history_query,
            TextFieldCapture::AutomationName => &mut self.automation.draft_name,
            TextFieldCapture::AutomationPrompt => &mut self.automation.draft_prompt,
            TextFieldCapture::AutomationSchedule => &mut self.automation.draft_schedule,
            TextFieldCapture::VphoneLabel => &mut self.devices.vphone_label,
            TextFieldCapture::VphonePairing => &mut self.devices.vphone_pairing_draft,
            TextFieldCapture::None => return false,
        };
        match key {
            "escape" | "Escape" | "tab" | "Tab" => {
                self.text_capture = TextFieldCapture::None;
            }
            "enter" | "Enter" | "return" => {
                self.text_capture = TextFieldCapture::None;
                if matches!(target, TextFieldCapture::BrowserUrl) {
                    let url = self.browser.url.trim().to_string();
                    if url.is_empty() {
                        self.toast_manager.push_warning("Enter a URL first");
                    } else {
                        self.browser.navigate(&url);
                    }
                }
            }
            "backspace" | "Backspace" => {
                text.pop();
            }
            "space" | "Space" => text.push(' '),
            _ => {
                let is_named = key.len() > 1
                    && key
                        .chars()
                        .all(|c| c.is_ascii_alphabetic() || c == '-' || c == '+' || c == '.');
                match target {
                    TextFieldCapture::BrowserUrl | TextFieldCapture::TerminalFilter => {
                        if !ctrl && !alt {
                            if is_named {
                                let token = match key {
                                    "comma" => ",",
                                    "period" | "dot" => ".",
                                    "slash" => "/",
                                    "backslash" => "\\",
                                    "minus" | "hyphen" => "-",
                                    "equal" | "equals" => "=",
                                    "semicolon" => ";",
                                    "quote" => "'",
                                    _ => "",
                                };
                                if !token.is_empty() {
                                    text.push_str(token);
                                }
                            } else if let Some(ch) = key.chars().next() {
                                text.push(if shift {
                                    ch.to_ascii_uppercase()
                                } else {
                                    ch
                                });
                            }
                        }
                    }
                    _ => {
                        if is_named {
                            if ctrl || alt {
                                text.push('+');
                            } else {
                                let token = match key {
                                    "comma" => ",",
                                    "period" | "dot" => ".",
                                    "slash" => "/",
                                    "backslash" => "\\",
                                    "minus" | "hyphen" => "-",
                                    "equal" | "equals" => "=",
                                    "semicolon" => ";",
                                    "quote" => "'",
                                    other => other,
                                };
                                if !text.is_empty()
                                    && !text.ends_with(' ')
                                    && !text.ends_with('+')
                                {
                                    text.push('+');
                                }
                                text.push_str(token);
                            }
                        } else if !ctrl && !alt {
                            if let Some(ch) = key.chars().next() {
                                text.push(if shift {
                                    ch.to_ascii_uppercase()
                                } else {
                                    ch
                                });
                            }
                        }
                    }
                }
            }
        }
        true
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
        }
    }
}
