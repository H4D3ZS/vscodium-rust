use super::*;

#[derive(Clone)]
pub struct TerminalState {
    // Terminal & Warp Blocks
    pub input: String,
    /// Caret position within `terminal_input`, as a byte index. Kept on a char
    /// boundary at all times so the Warp prompt supports real line editing
    /// (arrows, home/end, word ops) instead of append/backspace only.
    pub input_caret: usize,
    pub harness_picker: Option<Vec<&'static str>>,
    pub(crate) screen_view:
        Option<gpui_kit::gpui::Entity<crate::panels::terminal::TerminalScreenView>>,
    /// PTY revision last observed by the renderer.
    pub(crate) synced_revision: u64,
    pub pty: Option<Arc<crate::terminal_pty::NativePtySession>>,
    pub sessions: Vec<Arc<crate::terminal_pty::NativePtySession>>,
    pub active_idx: usize,
    pub blocks: Vec<crate::domain::terminal::TerminalBlock>,
    pub history: Vec<String>,
    pub history_idx: Option<usize>,
    pub warp_mode: bool,
    pub preferred_shell: String,
    pub shell_picker_open: bool,
    /// Working directory for Warp-mode commands. Separate from `workspace_root`
    /// so a `cd` in the terminal moves only the terminal, not the whole IDE.
    /// Empty means "follow the workspace root" (see `term_cwd`).
    pub cwd: std::path::PathBuf,
    pub filter_query: String,
    pub show_filter: bool,
    pub shell: crate::terminal_sh::HadesShell,
}

impl HadesNativeState {
    pub fn ensure_pty(&mut self) -> Option<Arc<crate::terminal_pty::NativePtySession>> {
        if self.terminal.sessions.is_empty() {
            let preferred = self.terminal.preferred_shell.clone();
            self.spawn_terminal(Some(&preferred));
        }
        if self.terminal.pty.is_none() && !self.terminal.sessions.is_empty() {
            self.terminal.pty = self
                .terminal
                .sessions
                .get(self.terminal.active_idx)
                .cloned();
        }
        self.terminal.active_pty()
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
            if self.workspace.is_open && self.workspace.root.is_dir() {
                let engine = self.services.as_ref().unwrap().state.ai.engine.clone();
                engine.set_root_path(self.workspace.root.clone());
            }
        }
        self.services.as_ref().unwrap()
    }

    pub fn spawn_terminal(&mut self, shell: Option<&str>) {
        let root = self.workspace_or_home();
        let idx = self.terminal.sessions.len() + 1;
        let portable_bash = ::engine::domain::workspace::ide_shell::resolve_git_bash_exe();
        let requested = shell.unwrap_or(self.terminal.preferred_shell.as_str());
        let lower = requested.to_ascii_lowercase();
        // On Unix, never launch a Windows-only shell saved in settings; fall
        // through to the platform default ($SHELL) in the empty-string branch.
        let win_only = matches!(
            lower.as_str(),
            "wsl" | "wsl.exe" | "cmd" | "cmd.exe" | "pwsh" | "powershell" | "powershell.exe"
        );
        let target_shell = if win_only && !cfg!(windows) {
            ""
        } else {
            lower.as_str()
        };
        let (shell_cmd, title_shell) = match target_shell {
            "sh" if cfg!(unix) => ("/bin/sh".to_string(), "sh"),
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
            "pwsh" | "powershell" | "powershell.exe" => ("powershell.exe".to_string(), "pwsh"),
            custom => {
                if custom.is_empty() {
                    if cfg!(windows) {
                        if let Some(ref p) = portable_bash {
                            (p.to_string_lossy().to_string(), "bash")
                        } else {
                            ("powershell.exe".to_string(), "pwsh")
                        }
                    } else {
                        let default_sh =
                            std::env::var("SHELL").unwrap_or_else(|_| "bash".to_string());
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
                    // A custom shell command/path: use the original, un-lowercased
                    // string so a case-sensitive path is preserved.
                    (requested.to_string(), "custom")
                }
            }
        };
        let title = format!("{idx}: {title_shell}");
        match crate::terminal_pty::NativePtySession::spawn_with_shell(&root, &shell_cmd, &title) {
            Ok(session) => {
                self.terminal.sessions.push(Arc::new(session));
                self.terminal.select(self.terminal.sessions.len() - 1);
            }
            Err(error) => self.toast_manager.push_error(&format!("Could not open terminal: {error}")),
        }
    }

    pub fn sync_terminal_lines(&mut self) {
        self.terminal.apply_warp_events();
        self.sync_classic_screen();
    }

    /// Take the emulator's view of the screen, but only when the terminal is on
    /// screen and has changed since the last copy.
    ///
    /// The emulator owns the scrollback, so this replaces rather than appends:
    /// appending drained lines was how the same output arrived twice whenever a
    /// program redrew a line in place.
    pub(crate) fn sync_classic_screen(&mut self) {
        let visible = self.layout.bottom_open
            && self.layout.bottom_tab == crate::domain::layout::BottomPanelTab::Terminal;
        let Some(pty) = self.terminal.active_pty().filter(|_| visible) else {
            return;
        };
        self.terminal.synced_revision = pty.revision();
    }

    pub fn execute_terminal_command(&mut self, cmd: &str) {
        let trimmed = cmd.trim();
        if trimmed.is_empty() {
            return;
        }
        self.terminal.remember_command(trimmed);

        if trimmed == "clear" || trimmed == "cls" {
            self.terminal.clear();
            self.terminal.clear_blocks();
            self.terminal.set_input(String::new());
            return;
        }

        if self.terminal.warp_mode {
            if self.run_warp_command(trimmed) {
                return;
            }
        } else {
            if self.terminal.active_pty().is_none() {
                self.ensure_pty();
            }
            if let Some(Err(error)) = self.terminal.active_pty().map(|pty| pty.send_line(trimmed)) {
                self.toast_manager
                    .push_error(&format!("Terminal input failed: {error}"));
            }
        }
        self.focus_terminal_after_run();
    }

    /// Show the terminal panel, focus it and clear the prompt line.
    fn focus_terminal_after_run(&mut self) {
        self.layout.bottom_tab = crate::domain::layout::BottomPanelTab::Terminal;
        self.layout.bottom_open = true;
        self.layout.focused = crate::domain::layout::FocusedPanel::Terminal;
        self.terminal.set_input(String::new());
    }

    /// Warp mode: run a built-in in-process, else start a PTY-backed block.
    /// Returns true when a built-in already finished the command (and the
    /// terminal was focused), false when an external block was started.
    fn run_warp_command(&mut self, command: &str) -> bool {
        let now = chrono::Local::now().format("%H:%M:%S").to_string();
        let block_id = format!(
            "block-{}",
            chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
        );
        let branch = if self.scm.branch.is_empty() {
            None
        } else {
            Some(self.scm.branch.clone())
        };
        let cwd = self.term_cwd();

        // Tier 1: Pure-Rust in-process GNU utilities (<0.1ms execution, 0 external processes)
        if crate::terminal_sh::HadesShell::is_builtin(command) {
            if let Some(res) = self.terminal.shell.execute_builtin(command, &cwd) {
                // A `cd` moves only the terminal, not the whole IDE workspace.
                if let Some(new_cwd) = res.new_cwd {
                    self.terminal.cwd = new_cwd;
                }
                let lines = crate::domain::terminal::cap_output(
                    res.stdout.into_iter().chain(
                        res.stderr
                            .into_iter()
                            .map(|err| format!("\x1b[31m{}\x1b[0m", err)),
                    ),
                );
                let block = crate::domain::terminal::TerminalBlock {
                    id: block_id,
                    command: command.to_string(),
                    cwd: self.term_cwd(),
                    branch,
                    timestamp: now,
                    duration_ms: Some(1),
                    exit_code: Some(res.exit_code),
                    is_running: false,
                    lines,
                    collapsed: false,
                };
                self.terminal.push_block(block);
                self.focus_terminal_after_run();
                return true;
            }
        }

        let (exec_path, exec_args) = crate::terminal_sh::HadesShell::translate_external(
            command,
            &self.terminal.preferred_shell,
            &cwd,
        );
        self.spawn_terminal_block(block_id, command.to_string(), cwd, exec_path, exec_args);
        false
    }

    pub(crate) fn start_task_terminal(
        &mut self,
        command: String,
        cwd: PathBuf,
        executable: String,
        args: Vec<String>,
    ) -> Result<(), String> {
        if self
            .terminal
            .blocks
            .iter()
            .any(|block| block.is_running && block.command == command && block.cwd == cwd)
        {
            return Err("This task is already running in the Terminal".into());
        }
        let id = format!(
            "task-{}",
            chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
        );
        self.terminal.warp_mode = true;
        self.spawn_terminal_block(id, command, cwd, executable, args);
        self.focus_terminal_after_run();
        Ok(())
    }

    fn spawn_terminal_block(
        &mut self,
        id: String,
        command: String,
        cwd: PathBuf,
        executable: String,
        args: Vec<String>,
    ) {
        self.terminal
            .push_block(crate::domain::terminal::TerminalBlock {
                id: id.clone(),
                command,
                cwd: cwd.clone(),
                branch: (!self.scm.branch.is_empty()).then(|| self.scm.branch.clone()),
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                duration_ms: None,
                exit_code: None,
                is_running: true,
                lines: Vec::new(),
                collapsed: false,
            });
        crate::terminal_pty::run_warp_block(id, executable, args, cwd);
    }

    pub fn submit_terminal_input(&mut self) {
        if !self.terminal.warp_mode || !self.terminal.send_input_to_running_block() {
            let input = std::mem::take(&mut self.terminal.input);
            self.terminal.input_caret = 0;
            self.execute_terminal_command(&input);
        }
    }

    /// The working directory Warp commands run in: the terminal's own cwd once a
    /// `cd` has moved it to a real directory, otherwise the IDE workspace root.
    pub fn term_cwd(&self) -> std::path::PathBuf {
        if !self.terminal.cwd.as_os_str().is_empty() && self.terminal.cwd.is_dir() {
            self.terminal.cwd.clone()
        } else {
            self.workspace.root.clone()
        }
    }

    /// Deterministic terminal command suggestion based on the real workspace layout.
    /// Returns None when nothing sensible can be suggested.
    pub fn suggest_terminal_command(&self) -> Option<String> {
        if !self.workspace.is_open {
            return None;
        }
        let root = &self.workspace.root;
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

impl Default for TerminalState {
    fn default() -> Self {
        Self {
            input: String::new(),
            input_caret: 0,
            screen_view: None,
            harness_picker: None,
            synced_revision: 0,
            pty: None,
            sessions: Vec::new(),
            active_idx: 0,
            blocks: Vec::new(),
            history: Vec::new(),
            history_idx: None,
            warp_mode: false,
            shell_picker_open: false,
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
        }
    }
}
