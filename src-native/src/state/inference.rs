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
        self.toast_manager.push_info(&format!("Inference backend: {name}"));
    }

    pub fn is_ternary_bonsai(name: &str) -> bool {
        let lower = name.to_lowercase();
        lower.contains("bonsai")
            || lower.contains("ternary")
            || lower.contains("hikari07jp")
    }

    pub fn set_kortex_model(&mut self, model: &str) {
        self.inference.selected_model = model.to_string();
        self.models.agent_model = model.to_string();
        self.inference.backend = "kortex".to_string();
        if Self::is_ternary_bonsai(model) {
            self.ensure_kortex_server_running();
        }
        self.inference.model_picker_open = false;
        self.toast_manager.push_info(&format!("Model selected: {model}"));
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
            self.inference_health.endpoint = "http://127.0.0.1:8001".to_string();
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
                if c.get("http://127.0.0.1:8001/health").send().map(|r| r.status().is_success()).unwrap_or(false) {
                    self.inference.server_running = true;
                    self.inference.backend = "kortex".to_string();
                    self.inference_health.endpoint = "http://127.0.0.1:8001".to_string();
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
        let status = if self.inference.claude_code_cli { "enabled" } else { "disabled" };
        self.toast_manager.push_info(&format!("Claude Code CLI: {status}"));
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
        } else {
            let mut search_roots = Vec::new();

            // 1. Current executable directory and parent hierarchy (critical for installed app)
            if let Ok(exe) = std::env::current_exe() {
                let mut curr = exe.parent();
                for _ in 0..5 {
                    if let Some(dir) = curr {
                        search_roots.push(dir.to_path_buf());
                        curr = dir.parent();
                    } else {
                        break;
                    }
                }
            }

            // 2. Workspace root (if open)
            if self.workspace.is_open && self.workspace.root.is_dir() {
                search_roots.push(self.workspace.root.clone());
            }

            // 3. Current working directory
            if let Ok(cwd) = std::env::current_dir() {
                search_roots.push(cwd);
            }

            // 4. Local installation path
            if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
                search_roots.push(PathBuf::from(local_app).join("VSCodium Rust"));
            }

            // Selected model, else the first GGUF this machine actually has.
            // Never invent a name: an empty selection with no local file is a
            // hard error reported to the user, not a silent substitution.
            let raw_model = if !self.inference.selected_model.is_empty() {
                self.inference.selected_model.clone()
            } else if !self.models.agent_model.is_empty() {
                self.models.agent_model.clone()
            } else {
                self.models.available
                    .iter()
                    .find(|m| m.to_lowercase().ends_with(".gguf"))
                    .cloned()
                    .unwrap_or_default()
            };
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

            // ── Resolve model file ──────────────────────────────────────────
            let mut resolved_model_path = None;

            // 0. Primary resolution via locate_local_model_file
            if let Some(p) = self.locate_local_model_file(&raw_model) {
                if p.is_file() {
                    resolved_model_path = Some(p);
                } else if p.is_dir() {
                    if let Ok(entries) = std::fs::read_dir(&p) {
                        for entry in entries.flatten() {
                            let ep = entry.path();
                            if ep.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gguf")) {
                                resolved_model_path = Some(ep);
                                break;
                            }
                        }
                    }
                }
            }
            if resolved_model_path.is_none() {
                if let Some(p) = self.locate_local_model_file(&model_name) {
                    if p.is_file() {
                        resolved_model_path = Some(p);
                    } else if p.is_dir() {
                        if let Ok(entries) = std::fs::read_dir(&p) {
                            for entry in entries.flatten() {
                                let ep = entry.path();
                                if ep.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gguf")) {
                                    resolved_model_path = Some(ep);
                                    break;
                                }
                            }
                        }
                    }
                }
            }

            // Dedicated resolution for Tartarus Reflex model
            if resolved_model_path.is_none() && (raw_model.to_lowercase().contains("tartarus") || model_name.to_lowercase().contains("tartarus")) {
                for root in &search_roots {
                    for cand in [
                        root.join("models").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                        root.join("training").join("output").join("tartarus_0.5b_reflex_merged").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                        root.join("training").join("output").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                        root.join("kortex").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                        root.join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    ] {
                        if cand.is_file() {
                            resolved_model_path = Some(cand);
                            break;
                        }
                    }
                    if resolved_model_path.is_some() { break; }
                }
            }

            if resolved_model_path.is_none() {
                let mut hub_dirs = Vec::new();
                if let Ok(user_profile) = std::env::var("USERPROFILE") {
                    hub_dirs.push(PathBuf::from(&user_profile).join(".cache").join("huggingface").join("hub"));
                }
                if let Ok(home) = std::env::var("HOME") {
                    hub_dirs.push(PathBuf::from(&home).join(".cache").join("huggingface").join("hub"));
                }
                if let Some(h) = dirs::home_dir() {
                    let p = h.join(".cache").join("huggingface").join("hub");
                    if !hub_dirs.contains(&p) {
                        hub_dirs.push(p);
                    }
                }

                for hf_hub in &hub_dirs {
                    if !hf_hub.is_dir() { continue; }

                    // Check Hikari07jp Ternary Bonsai snapshots specifically
                    if is_bonsai {
                        let bonsai_repo = hf_hub.join("models--Hikari07jp--Ternary-Bonsai-27B-Abliterated-LowDeg-GGUF");
                        if bonsai_repo.is_dir() {
                            // Check .lemonade_registry.json for snapshot_id
                            let reg_path = bonsai_repo.join(".lemonade_registry.json");
                            if let Ok(contents) = std::fs::read_to_string(&reg_path) {
                                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&contents) {
                                    if let Some(snap_id) = parsed.get("snapshot_id").and_then(|v| v.as_str()) {
                                        let cand = bonsai_repo.join("snapshots").join(snap_id).join("Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf");
                                        if cand.is_file() {
                                            resolved_model_path = Some(cand);
                                            break;
                                        }
                                    }
                                }
                            }

                            // Check all snapshot dirs in this repo
                            let snaps_dir = bonsai_repo.join("snapshots");
                            if snaps_dir.is_dir() {
                                if let Ok(snaps) = std::fs::read_dir(&snaps_dir) {
                                    for snap in snaps.flatten() {
                                        if snap.path().is_dir() {
                                            let cand = snap.path().join("Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf");
                                            if cand.is_file() {
                                                resolved_model_path = Some(cand);
                                                break;
                                            }
                                            if let Ok(entries) = std::fs::read_dir(snap.path()) {
                                                for file in entries.flatten() {
                                                    let p = file.path();
                                                    if p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gguf")) {
                                                        resolved_model_path = Some(p);
                                                        break;
                                                    }
                                                }
                                            }
                                            if resolved_model_path.is_some() { break; }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if resolved_model_path.is_some() { break; }

                    // General hub scan
                    if let Ok(repos) = std::fs::read_dir(hf_hub) {
                        for repo in repos.flatten() {
                            let repo_name = repo.file_name().to_string_lossy().to_lowercase();
                            let repo_is_bonsai = is_bonsai && (repo_name.contains("bonsai") || repo_name.contains("hikari"));
                            let snap_dir = repo.path().join("snapshots");
                            if snap_dir.is_dir() {
                                if let Ok(snaps) = std::fs::read_dir(&snap_dir) {
                                    for snap in snaps.flatten() {
                                        if repo_is_bonsai {
                                            let cand = snap.path().join("Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf");
                                            if cand.is_file() {
                                                resolved_model_path = Some(cand);
                                                break;
                                            }
                                        }
                                        let cand = snap.path().join(&model_name);
                                        if cand.is_file() {
                                            resolved_model_path = Some(cand);
                                            break;
                                        }
                                        if let Ok(files) = std::fs::read_dir(snap.path()) {
                                            for f in files.flatten() {
                                                let fn_str = f.file_name().to_string_lossy().to_string();
                                                if fn_str.eq_ignore_ascii_case(&model_name)
                                                    || (is_bonsai && fn_str.to_lowercase().contains("bonsai") && fn_str.to_lowercase().ends_with(".gguf"))
                                                {
                                                    resolved_model_path = Some(f.path());
                                                    break;
                                                }
                                            }
                                        }
                                        if resolved_model_path.is_some() { break; }
                                    }
                                }
                            }
                            if resolved_model_path.is_some() { break; }
                        }
                    }
                    if resolved_model_path.is_some() { break; }
                }
            }

            // Also check search roots for local models
            if resolved_model_path.is_none() {
                for root in &search_roots {
                    let mut cands = vec![
                        root.join("kortex").join(&model_name),
                        root.join("models").join(&model_name),
                        root.join(&model_name),
                    ];
                    if is_bonsai {
                        cands.push(root.join("models").join("Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf"));
                        cands.push(root.join("kortex").join("Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf"));
                        cands.push(root.join("Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf"));
                    }
                    for c in &cands {
                        if c.is_file() {
                            resolved_model_path = Some(c.clone());
                            break;
                        }
                    }
                    if resolved_model_path.is_some() { break; }
                }
            }

            // ── Resolve Kortex / Prism llama-server binary ──────────────────
            let mut resolved_bin = None;
            for root in &search_roots {
                let candidates = [
                    root.join("kortex").join("prism-b9596").join("llama-server.exe"),
                    root.join("kortex").join("prism-vulkan-win").join("llama-server.exe"),
                    root.join("kortex").join("ROCmFPX").join("build-gfx1200-win").join("bin").join("llama-server.exe"),
                    root.join("binaries").join("rocmfpx").join("llama-server.exe"),
                    root.join("release-bundle").join("kortex").join("prism-b9596").join("llama-server.exe"),
                    root.join("release-bundle").join("binaries").join("rocmfpx").join("llama-server.exe"),
                    root.join("binaries").join("kortex").join("llama-server.exe"),
                    root.join("llama-server.exe"),
                ];
                for bin in &candidates {
                    if bin.is_file() {
                        resolved_bin = Some(bin.clone());
                        break;
                    }
                }
                if resolved_bin.is_some() { break; }
            }

            // ── Validate and Launch ─────────────────────────────────────────
            let Some(bin) = resolved_bin else {
                self.toast_manager.push_error("Cannot locate Kortex llama-server.exe in installation or workspace.");
                return;
            };

            let Some(model_file) = resolved_model_path else {
                self.toast_manager.push_error(&format!("Cannot locate model file for '{model_name}'."));
                return;
            };

            let mut cmd = std::process::Command::new(&bin);
            if let Some(parent) = bin.parent() {
                cmd.current_dir(parent);
            }
            let mut launch_args = vec![
                "-m".to_string(),
                model_file.to_string_lossy().to_string(),
                "-ngl".to_string(),
                "99".to_string(),
                "--port".to_string(),
                "8001".to_string(),
                "--host".to_string(),
                "127.0.0.1".to_string(),
                "-c".to_string(),
                if is_bonsai { "16384".to_string() } else { "32768".to_string() },
            ];
            if is_bonsai {
                launch_args.push("-fit".to_string());
                launch_args.push("off".to_string());
            }
            launch_args.push("--repeat-penalty".to_string());
            launch_args.push("1.15".to_string());
            launch_args.push("--presence-penalty".to_string());
            launch_args.push("0.2".to_string());
            cmd.args(&launch_args);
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
                    self.inference_health.endpoint = "http://127.0.0.1:8001".to_string();
                    self.toast_manager.push_info(&format!("Kortex active on :8001 · {}", model_name));
                }
                Err(e) => {
                    self.toast_manager.push_error(&format!("Failed to start Kortex: {e}"));
                }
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
