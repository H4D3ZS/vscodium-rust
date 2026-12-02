use super::*;

#[derive(Clone)]
pub struct InferenceState {
    // Kortex Services
    pub chunks_indexed: usize,
    pub indexing_status: String,
    pub kv_running: bool,
    // Inference Backend & Engine Runtime
    pub backend: String,
    pub server_running: bool,
    pub server_pid: Option<u32>,
    pub selected_model: String,
    pub claude_code_cli: bool,
    pub route_via: String,
    pub openai_url: String,
    pub model_picker_open: bool,
    pub route_dropdown_open: bool,
}

impl HadesNativeState {
    pub(crate) fn inference_probe_target(&self) -> (&'static str, &str) {
        if self.inference.server_running || self.inference.backend == "kortex" {
            ("Kortex", "http://127.0.0.1:8001")
        } else {
            ("Lemonade", &self.inference_health.lemonade_endpoint)
        }
    }

    pub fn toggle_inference_health(&mut self) {
        self.inference_health.toggle_visibility();
    }

    pub fn set_ai_inference_backend(&mut self, backend: &str) {
        self.inference.backend = backend.to_string();
        let name = match backend {
            "kortex" => "Kortex ROCmFPX / Vulkan Ternary (127.0.0.1:8001)",
            "lemonade" => "Lemonade Local Daemon (127.0.0.1:13305)",
            "openai" => "OpenAI-compatible API",
            _ => backend,
        };
        self.toast_manager
            .push_info(&format!("Inference backend: {name}"));
    }

    pub fn is_ternary_bonsai(name: &str) -> bool {
        let lower = name.to_lowercase();
        lower.contains("bonsai") || lower.contains("ternary") || lower.contains("hikari07jp")
    }

    pub fn set_kortex_model(&mut self, model: &str) {
        self.inference.selected_model = model.to_string();
        self.models.agent_model = model.to_string();
        self.inference.backend = "kortex".to_string();
        if Self::is_ternary_bonsai(model) {
            self.ensure_kortex_server_running();
        }
        self.inference.model_picker_open = false;
        self.toast_manager
            .push_info(&format!("Model selected: {model}"));
    }

    pub fn ensure_kortex_server_running(&mut self) -> bool {
        // Check if Kortex / llama-server is already alive on port 8001
        let is_up = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(350))
            .build()
            .ok()
            .and_then(|c| c.get("http://127.0.0.1:8001/health").send().ok())
            .map(|r| r.status().is_success())
            .unwrap_or(false);

        if is_up {
            self.inference.server_running = true;
            self.inference.backend = "kortex".to_string();
            return true;
        }

        self.inference.server_running = false;
        self.toggle_kortex_server();

        // Brief poll for server ready (up to 3s)
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(250))
            .build()
            .ok();
        if let Some(c) = client {
            for _ in 0..12 {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if c.get("http://127.0.0.1:8001/health")
                    .send()
                    .map(|r| r.status().is_success())
                    .unwrap_or(false)
                {
                    self.inference.server_running = true;
                    self.inference.backend = "kortex".to_string();
                    return true;
                }
            }
        }
        self.inference.server_running
    }

    pub fn toggle_inference_model_picker(&mut self) {
        self.inference.model_picker_open = !self.inference.model_picker_open;
    }

    pub fn toggle_claude_code_cli(&mut self) {
        self.inference.claude_code_cli = !self.inference.claude_code_cli;
        let status = if self.inference.claude_code_cli {
            "enabled"
        } else {
            "disabled"
        };
        self.toast_manager
            .push_info(&format!("Claude Code CLI: {status}"));
    }

    pub fn toggle_route_dropdown(&mut self) {
        self.inference.route_dropdown_open = !self.inference.route_dropdown_open;
    }

    pub fn set_route_messages_via(&mut self, route: &str) {
        self.inference.route_via = route.to_string();
        self.inference.route_dropdown_open = false;
        self.toast_manager.push_info(&format!("Route: {route}"));
    }

    pub fn toggle_kortex_server(&mut self) {
        if self.inference.server_running {
            self.stop_kortex_server();
        } else {
            self.start_kortex_server();
        }
    }

    fn stop_kortex_server(&mut self) {
        if let Some(pid) = self.inference.server_pid.take() {
            #[cfg(windows)]
            {
                let _ = std::process::Command::new("taskkill")
                    .args(["/F", "/PID", &pid.to_string()])
                    .output();
            }
            #[cfg(not(windows))]
            {
                let _ = std::process::Command::new("kill")
                    .args(["-9", &pid.to_string()])
                    .output();
            }
        } else {
            #[cfg(windows)]
            {
                let _ = std::process::Command::new("taskkill")
                    .args(["/F", "/IM", "llama-server.exe"])
                    .output();
            }
        }
        self.inference.server_running = false;
        self.toast_manager.push_info("Kortex engine stopped.");
    }

    /// Selected model, else the first GGUF this machine actually has.
    /// Never invent a name: an empty selection with no local file is a
    /// hard error reported to the user, not a silent substitution.
    fn kortex_raw_model(&self) -> String {
        if !self.inference.selected_model.is_empty() {
            self.inference.selected_model.clone()
        } else if !self.models.agent_model.is_empty() {
            self.models.agent_model.clone()
        } else {
            self.models
                .available
                .iter()
                .find(|m| m.to_lowercase().ends_with(".gguf"))
                .cloned()
                .unwrap_or_default()
        }
    }

    fn resolve_kortex_model_file(
        &self,
        raw_model: &str,
        model_name: &str,
        is_bonsai: bool,
        roots: &[PathBuf],
    ) -> Option<PathBuf> {
        use super::kortex_launch as kl;
        let is_tartarus = raw_model.to_lowercase().contains("tartarus")
            || model_name.to_lowercase().contains("tartarus");
        self.locate_local_model_file(raw_model)
            .and_then(kl::gguf_in)
            .or_else(|| {
                self.locate_local_model_file(model_name)
                    .and_then(kl::gguf_in)
            })
            .or_else(|| {
                if is_tartarus {
                    kl::find_tartarus(roots)
                } else {
                    None
                }
            })
            .or_else(|| kl::find_in_hf_hub(model_name, is_bonsai))
            .or_else(|| kl::find_in_roots(roots, model_name, is_bonsai))
    }

    fn start_kortex_server(&mut self) {
        use super::kortex_launch as kl;
        let roots = kl::search_roots(
            self.workspace
                .is_open
                .then_some(self.workspace.root.as_path()),
        );
        let raw_model = self.kortex_raw_model();
        if raw_model.is_empty() {
            self.toast_manager
                .push_error("No model selected and no local GGUF found. Add a .gguf to kortex/ or pick a model in Settings.");
            return;
        }
        if !std::path::Path::new(&raw_model).is_file()
            && !self.models.available.iter().any(|m| m == &raw_model)
        {
            // Keep the selection, but say plainly that it is not on disk.
            self.toast_manager.push_warning(&format!(
                "'{raw_model}' is not a local file; Kortex will look for it in kortex/ and models/."
            ));
        }
        let model_name = Self::resolve_ai_model_id(&raw_model);
        let is_bonsai = Self::is_ternary_bonsai(&raw_model) || Self::is_ternary_bonsai(&model_name);
        let model_file = self.resolve_kortex_model_file(&raw_model, &model_name, is_bonsai, &roots);
        let Some(bin) = kl::find_server_bin(&roots) else {
            self.toast_manager
                .push_error("Cannot locate a llama-server binary. Install llama.cpp (macOS: `brew install llama.cpp`), set LLAMA_SERVER_PATH, or place the binary under a kortex/ folder.");
            return;
        };
        let Some(model_file) = model_file else {
            self.toast_manager
                .push_error(&format!("Cannot locate model file for '{model_name}'."));
            return;
        };
        self.spawn_kortex(&bin, &model_file, is_bonsai, &model_name);
    }

    fn spawn_kortex(&mut self, bin: &Path, model_file: &Path, is_bonsai: bool, model_name: &str) {
        let mut cmd = std::process::Command::new(bin);
        if let Some(parent) = bin.parent() {
            cmd.current_dir(parent);
        }
        cmd.args(super::kortex_launch::launch_args(model_file, is_bonsai));
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        match cmd.spawn() {
            Ok(child) => {
                self.inference.server_pid = Some(child.id());
                self.inference.server_running = true;
                self.inference.backend = "kortex".to_string();
                self.toast_manager
                    .push_info(&format!("Kortex active on :8001 · {}", model_name));
            }
            Err(e) => {
                self.toast_manager
                    .push_error(&format!("Failed to start Kortex: {e}"));
            }
        }
    }

    pub fn toggle_vision_chat(&mut self) {
        self.vision_chat_enabled = !self.vision_chat_enabled;
        self.save_session();
    }
}

impl InferenceState {
    pub fn new(selected_model: String) -> Self {
        Self {
            chunks_indexed: 0,
            indexing_status: "Idle".to_string(),
            kv_running: false,
            backend: "kortex".to_string(),
            server_running: false,
            server_pid: None,
            selected_model,
            claude_code_cli: true,
            route_via: "Auto (Kortex proxy if running)".to_string(),
            openai_url: "http://127.0.0.1:8000/v1".to_string(),
            model_picker_open: false,
            route_dropdown_open: false,
        }
    }
}
