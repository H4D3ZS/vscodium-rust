use super::*;

impl HadesNativeState {
    /// Real agent skills: workflow definitions discovered in the workspace,
    /// mirroring the backend WorkflowEngine scan (`.agents/workflows` and the
    /// legacy `.agent/workflows` directory). Returns (name, description, steps).
    pub fn workspace_workflows(&self) -> Vec<(String, String, usize)> {
        let mut out: Vec<(String, String, usize)> = Vec::new();
        if !self.workspace.is_open {
            return out;
        }
        for dir in [
            self.workspace.root.join(".agents").join("workflows"),
            self.workspace.root.join(".agent").join("workflows"),
        ] {
            let entries = match std::fs::read_dir(&dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() || !p.extension().map(|x| x == "md").unwrap_or(false) {
                    continue;
                }
                let Ok(content) = std::fs::read_to_string(&p) else {
                    continue;
                };
                let name = p
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                if out.iter().any(|(n, _, _)| *n == name) {
                    continue;
                }
                let desc = content
                    .lines()
                    .find(|l| l.starts_with("# "))
                    .map(|l| l[2..].trim().to_string())
                    .unwrap_or_default();
                let steps = content
                    .lines()
                    .filter(|l| {
                        let t = l.trim_start();
                        t.starts_with("- ") || t.starts_with("* ")
                    })
                    .count();
                out.push((name, desc, steps));
            }
        }
        out
    }

    /// Real agent steering: rule files discovered in the workspace rule
    /// directories the backend scans (`.agents/rules`, `.agent/rules`,
    /// `.cursor/rules`). Returns (file, first-line-title).
    pub fn workspace_rules(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        if !self.workspace.is_open {
            return out;
        }
        for dir in [
            self.workspace.root.join(".agents").join("rules"),
            self.workspace.root.join(".agent").join("rules"),
            self.workspace.root.join(".cursor").join("rules"),
        ] {
            let entries = match std::fs::read_dir(&dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let rel = p
                    .strip_prefix(&self.workspace.root)
                    .map(|r| r.to_string_lossy().to_string())
                    .unwrap_or_else(|_| p.to_string_lossy().to_string());
                if out.iter().any(|(r, _)| *r == rel) {
                    continue;
                }
                let title = std::fs::read_to_string(&p)
                    .ok()
                    .and_then(|c| {
                        c.lines()
                            .find(|l| l.starts_with("# "))
                            .map(|l| l[2..].trim().to_string())
                    })
                    .unwrap_or_default();
                out.push((rel, title));
            }
        }
        out
    }

    /// Ask the agent to run a saved workflow.
    ///
    /// Named explicitly rather than described in prose: a model told to "run
    /// the review workflow" may paraphrase the steps itself instead of calling
    /// the tool, which skips the per-step record entirely.
    pub fn run_workflow(&mut self, name: &str) {
        if self.chat.thinking {
            self.toast_manager
                .push_warning("A turn is already running — wait for it to finish");
            return;
        }
        let prompt = format!(
            "Use the run_workflow tool with workflow=\"{name}\". Report each step's result."
        );
        if self.send_ai_prompt(&prompt) {
            self.layout.right_tab = RightSidebarTab::AgentChat;
            self.toast_manager
                .push_info(&format!("Running workflow \"{name}\""));
        }
    }

    /// Recent workflow runs, newest first. Read from the same file the engine
    /// appends to after each run.
    pub fn workflow_runs(&self) -> Vec<::engine::domain::services::workflow::Run> {
        let path = ::engine::domain::services::workflow::runs_path(None);
        let mut runs = ::engine::domain::services::workflow::load_runs(&path);
        runs.reverse();
        runs
    }

    pub fn workspace_quick_commands(&self) -> Vec<&'static str> {
        if !self.workspace.is_open {
            return vec!["git status", "ls -la", "pwd", "whoami"];
        }
        let root = &self.workspace.root;
        if root.join("Cargo.toml").is_file() {
            vec![
                "cargo check",
                "cargo test",
                "git status",
                "git diff",
                "ls -la",
            ]
        } else if root.join("package.json").is_file() {
            vec![
                "npm test",
                "npm run dev",
                "git status",
                "git diff",
                "ls -la",
            ]
        } else if root.join("pyproject.toml").is_file() || root.join("requirements.txt").is_file() {
            vec![
                "python -m pytest",
                "python main.py",
                "git status",
                "git diff",
                "ls -la",
            ]
        } else if root.join("go.mod").is_file() {
            vec![
                "go test ./...",
                "go run .",
                "git status",
                "git diff",
                "ls -la",
            ]
        } else {
            vec!["git status", "git diff", "git log --oneline -n 5", "ls -la"]
        }
    }

    pub fn toggle_hook(&mut self, id: &str) {
        if let Some(hook) = self.agent_hooks.iter_mut().find(|h| h.id == id) {
            hook.enabled = !hook.enabled;
        }
    }

    pub fn add_hook(&mut self, pattern: &str, prompt: &str) {
        let count = self.agent_hooks.len() + 1;
        self.agent_hooks.push(AgentHook {
            id: format!("hook-{count}"),
            pattern: pattern.to_string(),
            prompt: prompt.to_string(),
            enabled: true,
        });
    }

    pub fn delete_hook(&mut self, id: &str) {
        self.agent_hooks.retain(|h| h.id != id);
    }

    /// Create a starter canvas spec on disk under `.agent/canvases`.
    pub fn create_canvas(&mut self) -> Result<String, String> {
        if !self.workspace.is_open {
            return Err("No folder open".to_string());
        }
        let dir = self.workspace.root.join(".agent").join("canvases");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let now = chrono::Local::now().timestamp_millis();
        let id = format!("canvas-{now}");
        let spec = CanvasSpec {
            id: id.clone(),
            title: "Untitled canvas".to_string(),
            subtitle: Some("Created in the Canvases panel".to_string()),
            updated_at: now,
            blocks: vec![CanvasBlock::Markdown {
                content: "# Untitled canvas\n\nEdit .agent/canvases/ for the source of truth."
                    .to_string(),
            }],
        };
        let json = serde_json::to_string_pretty(&spec).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(format!("{id}.canvas.json")), json).map_err(|e| e.to_string())?;
        self.canvases = load_canvases(&self.workspace.root);
        Ok(id)
    }

    /// Whether a `.cursorrules` file currently exists in the workspace root.
    pub fn cursorrules_exists(&self) -> bool {
        self.workspace.is_open && self.workspace.root.join(".cursorrules").is_file()
    }

    /// Persist the current steering rules to `.cursorrules` in the workspace root.
    pub fn save_global_rules(&mut self) -> Result<(), String> {
        if !self.workspace.is_open {
            return Err("No folder open".to_string());
        }
        std::fs::write(self.workspace.root.join(".cursorrules"), &self.global_rules)
            .map_err(|e| e.to_string())
    }
}
