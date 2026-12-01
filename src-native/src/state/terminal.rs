use super::*;

impl HadesNativeState {
    pub fn clear_terminal(&mut self) {
        self.terminal_lines.clear();
        self.terminal_input.clear();
        self.terminal_active_prompt.clear();
        if let Some(pty) = self.active_pty() {
            pty.clear();
        }
    }

    pub fn active_pty(&self) -> Option<Arc<crate::terminal_pty::NativePtySession>> {
        self.terminal_sessions
            .get(self.active_terminal_idx)
            .cloned()
            .or_else(|| self.pty.clone())
    }

    pub fn ensure_pty(&mut self) -> Option<Arc<crate::terminal_pty::NativePtySession>> {
        if self.terminal_sessions.is_empty() {
            let preferred = self.terminal_preferred_shell.clone();
            self.spawn_terminal(Some(&preferred));
        }
        if self.pty.is_none() && !self.terminal_sessions.is_empty() {
            self.pty = self.terminal_sessions.get(self.active_terminal_idx).cloned();
        }
        self.active_pty()
    }

    pub fn ensure_services(&mut self) -> &AppServices {
        if self.services.is_none() {
            let config_dir = dirs::config_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("vscodium-rust");
            let services = AppServices::init(config_dir);
            // Engine events reach the native UI through this sink; without it
            // every `EditorState::emit` is dropped (tool permission prompts,
            // propose-edit, notifications…).
            if let Ok(mut slot) = services.state.event_sink.write() {
                *slot = Some(crate::engine_events::sink());
            }
            // Launch the enabled servers from mcp_servers.json for the agent.
            let mcp_engine = services.state.ai.engine.clone();
            ::engine::event_sink::spawn_detached(async move {
                if let Err(e) = mcp_engine.init_mcp_servers().await {
                    eprintln!("[MCP] startup failed: {e}");
                }
            });
            self.services = Some(services);
            // Point the freshly-created engine at the currently open workspace so
            // the AI root + per-project .aim memory match the folder on screen
            // from the very first prompt (lazy init — no heavy work at startup).
            if self.has_workspace && self.workspace_root.is_dir() {
                let engine = self.services.as_ref().unwrap().state.ai.engine.clone();
                engine.set_root_path(self.workspace_root.clone());
            }
        }
        self.services.as_ref().unwrap()
    }

    pub fn spawn_terminal(&mut self, shell: Option<&str>) {
        let root = self.workspace_or_home();
        let idx = self.terminal_sessions.len() + 1;
        let portable_bash = ::engine::domain::workspace::ide_shell::resolve_git_bash_exe();
        let target_shell = shell.unwrap_or(self.terminal_preferred_shell.as_str());
        let (shell_cmd, title_shell) = match target_shell {
            "bash" | "sh" => {
                if let Some(ref p) = portable_bash {
                    (p.to_string_lossy().to_string(), "bash")
                } else {
                    ("bash".to_string(), "bash")
                }
            }
            "wsl" | "wsl.exe" => ("wsl.exe".to_string(), "wsl"),
            "zsh" => ("zsh".to_string(), "zsh"),
            "fish" => ("fish".to_string(), "fish"),
            "cmd" | "cmd.exe" => ("cmd.exe".to_string(), "cmd"),
            "pwsh" | "powershell" | "powershell.exe" => {
                ("powershell.exe".to_string(), "pwsh")
            }
            custom => {
                if custom.is_empty() {
                    if cfg!(windows) {
                        if let Some(ref p) = portable_bash {
                            (p.to_string_lossy().to_string(), "bash")
                        } else {
                            ("powershell.exe".to_string(), "pwsh")
                        }
                    } else {
                        let default_sh = std::env::var("SHELL").unwrap_or_else(|_| "bash".to_string());
                        let title = if default_sh.contains("zsh") {
                            "zsh"
                        } else if default_sh.contains("fish") {
                            "fish"
                        } else {
                            "bash"
                        };
                        (default_sh, title)
                    }
                } else {
                    (custom.to_string(), "custom")
                }
            }
        };
        let title = format!("{idx}: {title_shell}");
        if let Ok(sess) =
            crate::terminal_pty::NativePtySession::spawn_with_shell(&root, &shell_cmd, &title)
        {
            let arc = Arc::new(sess);
            self.terminal_sessions.push(arc);
            self.active_terminal_idx = self.terminal_sessions.len() - 1;
            self.pty = Some(self.terminal_sessions[self.active_terminal_idx].clone());
            self.terminal_lines.clear();
        }
    }

    pub fn kill_active_terminal(&mut self) {
        let idx = self.active_terminal_idx;
        self.kill_terminal_idx(idx);
    }

    pub fn kill_terminal_idx(&mut self, idx: usize) {
        if self.terminal_sessions.len() > 1 && idx < self.terminal_sessions.len() {
            self.terminal_sessions.remove(idx);
            if self.active_terminal_idx >= self.terminal_sessions.len() {
                self.active_terminal_idx = self.terminal_sessions.len().saturating_sub(1);
            }
            self.pty = self
                .terminal_sessions
                .get(self.active_terminal_idx)
                .cloned();
            self.terminal_lines.clear();
            self.terminal_synced_revision = 0;
        } else if let Some(sess) = self.terminal_sessions.first() {
            sess.clear();
            self.terminal_lines.clear();
        }
    }

    pub fn select_terminal(&mut self, idx: usize) {
        if idx < self.terminal_sessions.len() {
            self.active_terminal_idx = idx;
            self.pty = Some(self.terminal_sessions[idx].clone());
            self.terminal_lines.clear();
            self.terminal_synced_revision = 0;
        }
    }

    pub fn sync_terminal_lines(&mut self) {
        self.apply_warp_events();
        self.sync_classic_screen();
    }

    /// Apply background command output: live snapshots, then final output and
    /// `Finish`, which marks a block done.
    pub(crate) fn apply_warp_events(&mut self) {
        use crate::domain::terminal::WarpEvent;
        let events = crate::terminal_pty::drain_warp_events();
        if events.is_empty() {
            return;
        }
        for ev in events {
            match ev {
                WarpEvent::Output { id, lines } => {
                    if let Some(block) = self.terminal_blocks.iter_mut().find(|b| b.id == id) {
                        block.lines = lines;
                    }
                }
                WarpEvent::Finish { id, duration_ms, exit_code } => {
                    if let Some(block) = self.terminal_blocks.iter_mut().find(|b| b.id == id) {
                        block.duration_ms = Some(duration_ms);
                        block.exit_code = Some(exit_code);
                        block.is_running = false;
                    }
                }
            }
        }
        self.trim_terminal_blocks();
    }

    /// Take the emulator's view of the screen, but only when the terminal is on
    /// screen and has changed since the last copy.
    ///
    /// The emulator owns the scrollback, so this replaces rather than appends:
    /// appending drained lines was how the same output arrived twice whenever a
    /// program redrew a line in place.
    pub(crate) fn sync_classic_screen(&mut self) {
        let visible = self.bottom_panel_open
            && self.active_bottom_tab == crate::domain::layout::BottomPanelTab::Terminal;
        let Some(pty) = self.active_pty().filter(|_| visible) else {
            return;
        };
        let revision = pty.revision();
        if revision == self.terminal_synced_revision {
            return;
        }
        self.terminal_synced_revision = revision;
        self.terminal_lines = pty.poll_tail(CLASSIC_VISIBLE_LINES);
        self.terminal_spans = pty.screen_spans();
        let prompt = pty.active_prompt.lock().map(|p| p.clone());
        if let Ok(prompt) = prompt {
            self.terminal_active_prompt = prompt;
        }
    }

    pub fn execute_terminal_command(&mut self, cmd: &str) {
        let trimmed = cmd.trim();
        if trimmed.is_empty() {
            return;
        }

        if self.terminal_history.last().map(|s| s.as_str()) != Some(trimmed) {
            self.terminal_history.push(trimmed.to_string());
            // Bound recent-command recall so a 24/7 session can't grow it forever.
            if self.terminal_history.len() > 1000 {
                let excess = self.terminal_history.len() - 1000;
                self.terminal_history.drain(0..excess);
            }
        }
        self.terminal_history_idx = None;

        if trimmed == "clear" || trimmed == "cls" {
            self.clear_terminal();
            self.clear_terminal_blocks();
            self.set_terminal_input(String::new());
            return;
        }

        let now = chrono::Local::now().format("%H:%M:%S").to_string();
        let block_id = format!("block-{}", chrono::Local::now().timestamp_nanos_opt().unwrap_or(0));
        let current_branch = if self.scm.branch.is_empty() {
            None
        } else {
            Some(self.scm.branch.clone())
        };

        if self.terminal_warp_mode {
            let command_str = trimmed.to_string();
            let cwd = self.term_cwd();

            // Tier 1: Pure-Rust in-process GNU utilities (<0.1ms execution, 0 external processes)
            if crate::terminal_sh::HadesShell::is_builtin(&command_str) {
                if let Some(res) = self.hades_shell.execute_builtin(&command_str, &cwd) {
                    // A `cd` moves only the terminal, not the whole IDE workspace.
                    if let Some(new_cwd) = res.new_cwd {
                        self.terminal_cwd = new_cwd;
                    }
                    let lines = crate::domain::terminal::cap_output(
                        res.stdout.into_iter().chain(
                            res.stderr.into_iter().map(|err| format!("\x1b[31m{}\x1b[0m", err)),
                        ),
                    );
                    let new_block = crate::domain::terminal::TerminalBlock {
                        id: block_id.clone(),
                        command: command_str,
                        cwd: self.term_cwd(),
                        branch: current_branch,
                        timestamp: now,
                        duration_ms: Some(1),
                        exit_code: Some(res.exit_code),
                        is_running: false,
                        lines,
                        collapsed: false,
                    };
                    self.push_terminal_block(new_block);
                    self.active_bottom_tab = crate::domain::layout::BottomPanelTab::Terminal;
                    self.bottom_panel_open = true;
                    self.focused_panel = crate::domain::layout::FocusedPanel::Terminal;
                    self.set_terminal_input(String::new());
                    return;
                }
            }

            let new_block = crate::domain::terminal::TerminalBlock {
                id: block_id.clone(),
                command: command_str.clone(),
                cwd: cwd.clone(),
                branch: current_branch,
                timestamp: now,
                duration_ms: None,
                exit_code: None,
                is_running: true,
                lines: Vec::new(),
                collapsed: false,
            };
            self.push_terminal_block(new_block);

            // Each block runs under its own PTY, so it is a real TTY: colour,
            // progress bars, live streaming, interactive stdin and Ctrl-C all
            // work. Output streams back through WARP_EVENT_QUEUE.
            let (exec_path, exec_args) = crate::terminal_sh::HadesShell::translate_external(
                &command_str,
                &self.terminal_preferred_shell,
                &cwd,
            );
            crate::terminal_pty::run_warp_block(block_id.clone(), exec_path, exec_args, cwd);
        } else {
            if self.active_pty().is_none() {
                self.ensure_pty();
            }
            if let Some(pty) = self.active_pty() {
                let _ = pty.send_line(trimmed);
            }
        }

        self.active_bottom_tab = crate::domain::layout::BottomPanelTab::Terminal;
        self.bottom_panel_open = true;
        self.focused_panel = crate::domain::layout::FocusedPanel::Terminal;
        self.set_terminal_input(String::new());
    }

    pub fn write_terminal_char(&mut self, ch: char) {
        let mut b = [0u8; 4];
        self.terminal_insert(ch.encode_utf8(&mut b));
    }

    pub fn delete_terminal_char(&mut self) {
        self.terminal_backspace();
    }

    pub fn submit_terminal_input(&mut self) {
        let input = std::mem::take(&mut self.terminal_input);
        self.terminal_input_caret = 0;
        self.execute_terminal_command(&input);
    }

    /// The working directory Warp commands run in: the terminal's own cwd once a
    /// `cd` has moved it to a real directory, otherwise the IDE workspace root.
    pub fn term_cwd(&self) -> std::path::PathBuf {
        if !self.terminal_cwd.as_os_str().is_empty() && self.terminal_cwd.is_dir() {
            self.terminal_cwd.clone()
        } else {
            self.workspace_root.clone()
        }
    }

    /// Replace the whole prompt line and park the caret at the end. Used by
    /// history recall, suggestions and quick-command pills.
    pub fn set_terminal_input(&mut self, s: String) {
        self.terminal_input = s;
        self.terminal_input_caret = self.terminal_input.len();
    }

    /// Deterministic terminal command suggestion based on the real workspace layout.
    /// Returns None when nothing sensible can be suggested.
    pub fn suggest_terminal_command(&self) -> Option<String> {
        if !self.has_workspace {
            return None;
        }
        let root = &self.workspace_root;
        if root.join("Cargo.toml").is_file() {
            return Some("cargo check".to_string());
        }
        if root.join("package.json").is_file() {
            return Some("npm test".to_string());
        }
        if root.join("pyproject.toml").is_file() || root.join("requirements.txt").is_file() {
            return Some("python -m pytest".to_string());
        }
        if root.join("go.mod").is_file() {
            return Some("go test ./...".to_string());
        }
        if !self.scm.branch.is_empty() {
            return Some("git status".to_string());
        }
        None
    }
}
