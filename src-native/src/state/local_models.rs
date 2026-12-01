use super::*;

#[derive(Clone)]
pub struct ModelState {
    // AI Agent (Cursor-like) state
    pub agent_mode: String,
    pub agent_model: String,
    pub available: Vec<String>,
    pub anthropic_key: String,
    pub openai_key: String,
    pub gemini_key: String,
    pub deepseek_key: String,
    pub modelscope_key: String,
    /// Live model listings per keyed provider, fetched from the provider's own
    /// /models endpoint (Sentient::list_models) — never hardcoded.
    pub byok: std::collections::HashMap<String, Vec<String>>,
    pub byok_loading: bool,
    pub byok_error: String,
    /// Provider explicitly recorded when the model was picked from the live
    /// BYOK listing. Routing trusts this over name-pattern guessing, so a pasted
    /// key always drives the cloud provider — no silent local fallback.
    pub provider: Option<String>,
}

impl ModelState {
    /// Model list is built from what this machine actually has: GGUFs found on
    /// disk across Linux, macOS, and Windows, plus keyed cloud providers.
    /// Returns the state and the default model id.
    pub fn detect(root: &Path) -> (Self, String) {
        // Model list is built from what this machine actually has: GGUFs found on
        // disk, plus one entry per cloud provider whose API key is present.
        let anthropic_api_key = HadesNativeState::read_initial_api_key("anthropic", "ANTHROPIC_API_KEY");
        let openai_api_key = HadesNativeState::read_initial_api_key("openai", "OPENAI_API_KEY");
        let gemini_api_key = HadesNativeState::read_initial_api_key("google", "GEMINI_API_KEY");
        let deepseek_api_key = HadesNativeState::read_initial_api_key("deepseek", "DEEPSEEK_API_KEY");
        let modelscope_api_key = HadesNativeState::read_initial_api_key("modelscope", "MODELSCOPE_API_KEY");

        // Model list is built from what this machine actually has: GGUFs found on
        // disk across Linux, macOS, and Windows, plus keyed cloud providers.
        let local_models = HadesNativeState::scan_local_gguf_models(root);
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
        let state = Self {
            agent_mode: "Agent".to_string(),
            agent_model: default_model.clone(),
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
        };
        (state, default_model)
    }
}

impl HadesNativeState {
    pub fn scan_dir_for_gguf(dir: &Path, models: &mut Vec<String>, depth: usize, max_depth: usize) {
        if depth > max_depth || !dir.is_dir() {
            return;
        }
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    Self::scan_dir_for_gguf(&path, models, depth + 1, max_depth);
                } else if let Some(ext) = path.extension() {
                    if ext.to_string_lossy().eq_ignore_ascii_case("gguf") {
                        if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                            // Filter out non-model vocab files
                            if file_name.starts_with("ggml-vocab") || file_name.starts_with("vocab-") {
                                continue;
                            }
                            if !models.contains(&file_name.to_string()) {
                                models.push(file_name.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    /// Cross-platform search roots where local LLM models (GGUF weights)
    /// may reside on Linux, macOS, or Windows.
    pub fn local_model_search_roots(workspace_root: &Path) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> = Vec::new();

        // 1. Hugging Face cache across Linux, macOS, and Windows
        if let Ok(hf_home) = std::env::var("HF_HOME") {
            let p = PathBuf::from(hf_home).join("hub");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        if let Some(cache) = dirs::cache_dir() {
            let p = cache.join("huggingface").join("hub");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        if let Some(home) = dirs::home_dir() {
            let p = home.join(".cache").join("huggingface").join("hub");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        if let Ok(user_profile) = std::env::var("USERPROFILE") {
            let p = PathBuf::from(user_profile).join(".cache").join("huggingface").join("hub");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }

        // 2. Lemonade Server models
        if let Some(home) = dirs::home_dir() {
            let p = home.join(".lemonade").join("models");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        if let Some(data_local) = dirs::data_local_dir() {
            let p = data_local.join("lemonade_server").join("models");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        // The macOS installer is system-wide, not per-user: it sets HF_HOME to
        // `/Library/Application Support/lemonade` for its own daemon only, so a
        // model pulled through Lemonade lands in a root nothing else knows
        // about. Without this the picker reports "none found on disk" while the
        // machine's only GGUF sits right there.
        #[cfg(target_os = "macos")]
        {
            let p = PathBuf::from("/Library/Application Support/lemonade").join("hub");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }

        // 3. LM Studio models
        if let Some(home) = dirs::home_dir() {
            let p = home.join(".cache").join("lm-studio").join("models");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        if let Some(data_local) = dirs::data_local_dir() {
            let p = data_local.join("lm-studio").join("models");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }

        // 4. Ollama models
        if let Ok(ollama_models) = std::env::var("OLLAMA_MODELS") {
            let p = PathBuf::from(ollama_models);
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
        if let Some(home) = dirs::home_dir() {
            let p = home.join(".ollama").join("models");
            if !roots.contains(&p) {
                roots.push(p);
            }
        }

        // 5. App Data / User Data directories (VSCodium Rust & vscodium-rust)
        if let Some(data_local) = dirs::data_local_dir() {
            for name in ["VSCodium Rust", "vscodium-rust"] {
                let base = data_local.join(name);
                for sub in ["kortex", "models"] {
                    let p = base.join(sub);
                    if !roots.contains(&p) {
                        roots.push(p);
                    }
                }
                if !roots.contains(&base) {
                    roots.push(base);
                }
            }
        }
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            let base = PathBuf::from(local_app).join("VSCodium Rust");
            for sub in ["kortex", "models"] {
                let p = base.join(sub);
                if !roots.contains(&p) {
                    roots.push(p);
                }
            }
            if !roots.contains(&base) {
                roots.push(base);
            }
        }
        if let Some(home) = dirs::home_dir() {
            let base = home.join(".vscodium-rust");
            for sub in ["kortex", "models"] {
                let p = base.join(sub);
                if !roots.contains(&p) {
                    roots.push(p);
                }
            }
        }

        // 6. Application Executable directory and parent roots
        if let Ok(exe) = std::env::current_exe() {
            let mut curr = exe.parent();
            for _ in 0..5 {
                if let Some(d) = curr {
                    if !roots.contains(&d.to_path_buf()) {
                        roots.push(d.to_path_buf());
                    }
                    curr = d.parent();
                } else {
                    break;
                }
            }
        }

        // 7. Workspace root and ancestor directories
        if workspace_root.is_dir()
            && !roots.contains(&workspace_root.to_path_buf()) {
                roots.push(workspace_root.to_path_buf());
            }
        if let Ok(cwd) = std::env::current_dir() {
            let mut curr = Some(cwd.as_path());
            for _ in 0..5 {
                if let Some(d) = curr {
                    if !roots.contains(&d.to_path_buf()) {
                        roots.push(d.to_path_buf());
                    }
                    curr = d.parent();
                } else {
                    break;
                }
            }
        }

        roots
    }

    /// Find a scanned GGUF's real file on disk, so the UI can say "on disk"
    /// or "missing" instead of guessing. Checks all cross-platform roots.
    pub fn locate_local_model_file(&self, file_name: &str) -> Option<PathBuf> {
        if file_name.is_empty() {
            return None;
        }
        let target = Path::new(file_name);
        if target.is_absolute() && target.is_file() {
            return Some(target.to_path_buf());
        }

        let roots = Self::local_model_search_roots(&self.workspace.root);

        // Dedicated resolution for Tartarus Reflex model
        if file_name.to_lowercase().contains("tartarus") {
            for root in &roots {
                for cand in [
                    root.join("models").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    root.join("training").join("output").join("tartarus_0.5b_reflex_merged").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    root.join("training").join("output").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    root.join("kortex").join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    root.join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                ] {
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }

        // General directory search across roots
        for root in &roots {
            for dir in [
                root.clone(),
                root.join("kortex"),
                root.join("models"),
                root.join("training").join("output"),
            ] {
                let direct = dir.join(file_name);
                if direct.is_file() {
                    return Some(direct);
                }
                if direct.is_dir() && (direct.join("config.json").is_file() || direct.join("model.safetensors").is_file()) {
                    return Some(direct);
                }
                // Check 1-level subdirectories for the target file
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        let sub = entry.path();
                        if sub.is_dir() {
                            let sub_file = sub.join(file_name);
                            if sub_file.is_file() {
                                return Some(sub_file);
                            }
                        }
                    }
                }
            }
        }

        // Hugging Face snapshot search across any hub directory
        for root in &roots {
            if root.file_name().map(|n| n == "hub").unwrap_or(false) && root.is_dir() {
                if let Ok(repos) = std::fs::read_dir(root) {
                    for repo in repos.flatten() {
                        let snaps = repo.path().join("snapshots");
                        let Ok(snapshot_dirs) = std::fs::read_dir(&snaps) else {
                            continue;
                        };
                        for snap in snapshot_dirs.flatten() {
                            let cand = snap.path().join(file_name);
                            if cand.is_file() {
                                return Some(cand);
                            }
                            if let Ok(files) = std::fs::read_dir(snap.path()) {
                                for f in files.flatten() {
                                    let fname = f.file_name().to_string_lossy().to_string();
                                    if fname.eq_ignore_ascii_case(file_name)
                                        || (file_name.to_lowercase().contains("escha")
                                            && fname.to_lowercase().contains("escha")
                                            && fname.to_lowercase().ends_with(".gguf"))
                                    {
                                        return Some(f.path());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        None
    }

    /// Models actually present on disk across Linux, macOS, and Windows.
    /// Nothing is seeded: an empty result means no local GGUF was found.
    pub fn scan_local_gguf_models(workspace_root: &Path) -> Vec<String> {
        let mut models: Vec<String> = Vec::new();
        let roots = Self::local_model_search_roots(workspace_root);

        for root in &roots {
            if !root.is_dir() {
                continue;
            }
            if root.file_name().map(|n| n == "hub").unwrap_or(false) {
                // Hugging Face Hub directory: deep scan for snapshots/*.gguf
                Self::scan_dir_for_gguf(root, &mut models, 0, 5);
            } else {
                Self::scan_dir_for_gguf(root, &mut models, 0, 2);
                for sub in ["kortex", "models", "training/output"] {
                    let p = root.join(sub);
                    if p.is_dir() {
                        Self::scan_dir_for_gguf(&p, &mut models, 0, 2);
                    }
                }
            }
        }

        // Fallback check for Tartarus Reflex model if present in training outputs
        if workspace_root.is_dir() {
            let has_tartarus = models.iter().any(|m| m.contains("tartarus") && m.ends_with(".gguf"));
            if !has_tartarus {
                let cand = workspace_root
                    .join("training")
                    .join("output")
                    .join("tartarus_0.5b_reflex_merged")
                    .join("tartarus_0.5b_reflex_merged-Q8_0.gguf");
                if cand.is_file() {
                    models.push("tartarus_0.5b_reflex_merged-Q8_0.gguf".to_string());
                }
            }
        }

        // Deduplicate and filter out non-models
        models.retain(|m| !m.starts_with("ggml-vocab") && !m.starts_with("vocab-"));
        if models.iter().any(|m| m.contains("tartarus") && m.ends_with(".gguf")) {
            models.retain(|m| m != "tartarus_0.5b_reflex_merged");
        }
        models.dedup();
        models
    }

    /// Cloud models this machine can actually reach: one entry per provider
    /// whose API key is present. No key, no model.
    pub fn credentialed_cloud_models(&self) -> Vec<String> {
        let mut out = Vec::new();
        let has = |k: &str| !k.trim().is_empty();
        if has(&self.models.anthropic_key) {
            out.push("Claude (Anthropic API)".to_string());
        }
        if has(&self.models.openai_key) {
            out.push("GPT (OpenAI API)".to_string());
        }
        if has(&self.models.gemini_key) {
            out.push("Gemini (Google AI API)".to_string());
        }
        if has(&self.models.deepseek_key) {
            out.push("DeepSeek V3 (DeepSeek API)".to_string());
        }
        if has(&self.models.modelscope_key) {
            out.push("Qwen (ModelScope API)".to_string());
        }
        out
    }

    pub fn toggle_model_picker(&mut self) {
        self.chat.model_picker_open = !self.chat.model_picker_open;
        if self.chat.model_picker_open {
            self.chat.mode_picker_open = false;
        }
    }

    pub fn toggle_mode_picker(&mut self) {
        self.chat.mode_picker_open = !self.chat.mode_picker_open;
        if self.chat.mode_picker_open {
            self.chat.model_picker_open = false;
        }
    }

    pub fn set_agent_model(&mut self, model: &str) {
        // Local/legacy picker selection: no explicit provider — routing falls
        // back to name-pattern matching (and then to the local backend).
        self.models.provider = None;
        self.models.agent_model = model.to_string();
        if model.to_lowercase().contains("tartarus") {
            self.inference.selected_model = "tartarus_0.5b_reflex_merged-Q8_0.gguf".to_string();
            if self.inference.backend != "lemonade" {
                self.inference.backend = "kortex".to_string();
                self.ensure_kortex_server_running();
            }
        } else if model.to_lowercase().contains("escha") {
            self.inference.selected_model = "Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf".to_string();
            if self.inference.backend != "lemonade" {
                self.inference.backend = "kortex".to_string();
                self.ensure_kortex_server_running();
            }
        } else if Self::is_ternary_bonsai(model) {
            self.inference.selected_model = "Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf".to_string();
            if self.inference.backend != "lemonade" {
                self.inference.backend = "kortex".to_string();
                self.ensure_kortex_server_running();
            }
        } else if model.to_lowercase().ends_with(".gguf") {
            self.inference.selected_model = model.to_string();
            if self.inference.backend != "lemonade" {
                self.inference.backend = "kortex".to_string();
                self.ensure_kortex_server_running();
            }
        }
        self.inference_health.select_model(model);
        self.chat.model_picker_open = false;
        self.toast_manager.push_info(&format!("Model switched: {model}"));
    }

    /// Select a model picked from a provider's LIVE listing. The id came
    /// straight from the provider's /models endpoint, so it is used verbatim
    /// (never rewritten by the local display-name table) and the provider is
    /// recorded explicitly — requests route to that cloud, not to local.
    pub fn set_cloud_agent_model(&mut self, model: &str, provider: &str) {
        self.models.agent_model = model.to_string();
        self.models.provider = Some(provider.to_string());
        self.inference_health.select_model(model);
        self.chat.model_picker_open = false;
        self.toast_manager
            .push_success(&format!("Model switched: {model} via {provider}"));
    }

    /// BYOK providers with a key stored, in stable display order.
    pub fn keyed_cloud_providers(&self) -> Vec<(&'static str, &'static str)> {
        let all = [
            ("anthropic", "Anthropic"),
            ("openai", "OpenAI"),
            ("google", "Google Gemini"),
            ("deepseek", "DeepSeek"),
            ("modelscope", "ModelScope"),
        ];
        all.into_iter()
            .filter(|(id, _)| match *id {
                "anthropic" => !self.models.anthropic_key.is_empty(),
                "openai" => !self.models.openai_key.is_empty(),
                "google" => !self.models.gemini_key.is_empty(),
                "deepseek" => !self.models.deepseek_key.is_empty(),
                "modelscope" => !self.models.modelscope_key.is_empty(),
                _ => false,
            })
            .collect()
    }

    pub fn set_agent_mode(&mut self, mode: &str) {
        self.models.agent_mode = mode.to_string();
        self.chat.mode_picker_open = false;
        self.toast_manager.push_info(&format!("Mode switched: {mode}"));
    }

    pub fn resolve_ai_model_id(display_name: &str) -> String {
        let m = display_name.trim();
        if m.eq_ignore_ascii_case("claude 3.5 sonnet") || m.eq_ignore_ascii_case("claude-3.5-sonnet") {
            return "claude-3-5-sonnet-20241022".to_string();
        }
        if m.eq_ignore_ascii_case("claude 3.7 sonnet") || m.eq_ignore_ascii_case("claude-3.7-sonnet") {
            return "claude-3-7-sonnet-20250219".to_string();
        }
        if m.eq_ignore_ascii_case("gemini 1.5 pro") || m.eq_ignore_ascii_case("gemini-1.5-pro") {
            return "gemini-1.5-pro".to_string();
        }
        if m.eq_ignore_ascii_case("gemini 2.0 flash") || m.eq_ignore_ascii_case("gemini-2.0-flash") {
            return "gemini-2.0-flash".to_string();
        }
        if m.eq_ignore_ascii_case("gpt-4o") {
            return "gpt-4o".to_string();
        }
        if m.eq_ignore_ascii_case("gpt-4o-mini") {
            return "gpt-4o-mini".to_string();
        }
        if m.eq_ignore_ascii_case("deepseek v3") || m.eq_ignore_ascii_case("deepseek-v3") {
            return "deepseek-chat".to_string();
        }
        if m.eq_ignore_ascii_case("deepseek r1") || m.eq_ignore_ascii_case("deepseek-r1") {
            return "deepseek-reasoner".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 2.5 coder (modelscope)")
            || m.eq_ignore_ascii_case("qwen-2.5-coder-32b")
            || m.eq_ignore_ascii_case("qwen2.5-coder-32b")
            || m.eq_ignore_ascii_case("qwen 2.5 coder 32b")
        {
            return "Qwen/Qwen2.5-Coder-32B-Instruct".to_string();
        }
        if m.eq_ignore_ascii_case("qwen max (modelscope)")
            || m.eq_ignore_ascii_case("qwen max")
            || m.eq_ignore_ascii_case("qwen-max")
        {
            return "qwen-max".to_string();
        }
        if m.eq_ignore_ascii_case("qwen plus (modelscope)")
            || m.eq_ignore_ascii_case("qwen plus")
            || m.eq_ignore_ascii_case("qwen-plus")
        {
            return "qwen-plus".to_string();
        }
        if m.eq_ignore_ascii_case("qwen turbo (modelscope)")
            || m.eq_ignore_ascii_case("qwen turbo")
            || m.eq_ignore_ascii_case("qwen-turbo")
        {
            return "qwen-turbo".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 3.8 turbo fable")
            || m.eq_ignore_ascii_case("qwen 3.8 turbo")
            || m.eq_ignore_ascii_case("qwen 3.8 fable")
            || m.eq_ignore_ascii_case("qwen 3.8 mtp")
            || m.eq_ignore_ascii_case("qwen 3.8 cold fusion")
            || m.eq_ignore_ascii_case("davidau qwen 3.8")
            || m.eq_ignore_ascii_case("qwen3.8-27b-turbo-fable")
            || m.to_lowercase().contains("turbo-fable")
        {
            return "Qwen3.8-27B-TURBO-Fable-Cold-Fusion-735-882-Heretic-Uncensored-NEO-CODER-MAX-MTP.gguf".to_string();
        }
        if m.eq_ignore_ascii_case("cyberpal")
            || m.eq_ignore_ascii_case("cyberpal 2.0")
            || m.eq_ignore_ascii_case("cyberpal 20b")
            || m.eq_ignore_ascii_case("cyberpal-20b")
            || m.eq_ignore_ascii_case("cyberpal2.0-20b")
            || m.to_lowercase().contains("cyberpal")
        {
            return "CyberPal2.0-20B-Threat-Management-SecOps.gguf".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 3.8 27b")
            || m.eq_ignore_ascii_case("qwen 3.8 · lemonade")
            || m.eq_ignore_ascii_case("qwen 3.8")
            || m.eq_ignore_ascii_case("qwen3.8")
            || m.eq_ignore_ascii_case("qwen-3.8-27b")
            || m.eq_ignore_ascii_case("qwen 3.8 27b cyber agentic")
            || m.eq_ignore_ascii_case("qwen 3.8 cyber")
            || m.eq_ignore_ascii_case("qwen 3.8 uncensored")
        {
            return "Qwen3.8-27B-Uncensored-Cyber-IQ4_XS-imatrix-fromq8.gguf".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 0.5b")
            || m.eq_ignore_ascii_case("qwen 0.5b · lemonade")
            || m.eq_ignore_ascii_case("qwen 0.8b")
            || m.eq_ignore_ascii_case("hades 0.5b")
            || m.eq_ignore_ascii_case("qwen-0.5b-featherweight")
            || m.eq_ignore_ascii_case("tartarus")
            || m.eq_ignore_ascii_case("tartarus 0.5b")
            || m.eq_ignore_ascii_case("tartarus reflex")
            || m.eq_ignore_ascii_case("tartarus-0.5b-reflex")
            || m.eq_ignore_ascii_case("tartarus_0.5b_reflex_merged")
            || m.eq_ignore_ascii_case("tartarus_0.5b_reflex_merged-q8_0.gguf")
            || m.to_lowercase().contains("tartarus")
        {
            return "tartarus_0.5b_reflex_merged-Q8_0.gguf".to_string();
        }

        if m.eq_ignore_ascii_case("qwen 3.5 4b")
            || m.eq_ignore_ascii_case("qwen 3.5 · lemonade")
            || m.eq_ignore_ascii_case("qwen 3.5")
            || m.eq_ignore_ascii_case("qwen3.5")
            || m.eq_ignore_ascii_case("qwen-3.5-4b")
        {
            return "Qwen3.5-4B-GGUF-Q5_K_M".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 3.8 35b")
            || m.eq_ignore_ascii_case("qwen 3.8 35b a3b")
            || m.eq_ignore_ascii_case("qwen 3.8 35b · lemonade")
            || m.eq_ignore_ascii_case("qwen3.8-35b-a3b")
            || m.eq_ignore_ascii_case("qwen3.8-35b-a3b-distill")
            || m.eq_ignore_ascii_case("qwen 3.8 35b a3b distill")
            || m.eq_ignore_ascii_case("qwen3.8-35b")
        {
            return "Qwen3.8-35B-A3B-Q4_K_M.gguf".to_string();
        }
        if m.eq_ignore_ascii_case("escha 35b")
            || m.eq_ignore_ascii_case("escha 35b abliterated")
            || m.eq_ignore_ascii_case("escha 35b deep reasoning")
            || m.eq_ignore_ascii_case("escha 35b · lemonade")
            || m.eq_ignore_ascii_case("escha 35b abliterated (qwen3.6-35b-a3b rocmfp2)")
            || m.eq_ignore_ascii_case("escha")
            || (m.contains("escha") && !m.ends_with(".gguf"))
        {
            return "Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf".to_string();
        }
        if Self::is_ternary_bonsai(m) {
            return "Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 3.8 27b (modelscope)")
            || m.eq_ignore_ascii_case("qwen 3.8 (modelscope)")
        {
            return "Qwen/Qwen3.8-27B".to_string();
        }
        if m.eq_ignore_ascii_case("qwen 3.5 35b (modelscope)") {
            return "Qwen/Qwen3.5-35B-A3B".to_string();
        }
        if m.eq_ignore_ascii_case("deepseek v4 pro (modelscope)") {
            return "deepseek-ai/DeepSeek-V4-Pro".to_string();
        }
        if m.eq_ignore_ascii_case("deepseek v4.1 flash (modelscope)") {
            return "deepseek-ai/DeepSeek-V4.1-Flash".to_string();
        }
        if m.eq_ignore_ascii_case("deepseek v3 (modelscope)") {
            return "deepseek-ai/DeepSeek-V3".to_string();
        }
        if m.eq_ignore_ascii_case("deepseek r1 (modelscope)") {
            return "deepseek-ai/DeepSeek-R1".to_string();
        }
        m.to_string()
    }

    pub fn resolve_ai_provider_and_url(&self, model: &str) -> (String, Option<String>) {
        let m = model.to_lowercase();
        // Security policy (real setting): when outbound network is blocked,
        // every request is forced onto a localhost backend — BYOK providers,
        // name hints, and explicit selections are all overridden.
        if self.settings.block_outbound_network {
            if self.inference.backend == "kortex" || self.inference.server_running {
                return ("kortex".to_string(), Some("http://127.0.0.1:8001".to_string()));
            }
            return ("lemonade".to_string(), Some("http://127.0.0.1:13305".to_string()));
        }
        // 0. Explicit provider recorded when the model was picked from a live
        //    BYOK listing — the source of truth, never guessed from the name,
        //    never silently rerouted to the local backend.
        if let Some(p) = &self.models.provider {
            return (p.clone(), None);
        }
        // Ternary Bonsai & Tartarus Reflex require the custom Kortex / ROCmFPX / Prism llama fork (port 8001)
        // when Kortex is the active backend.
        if self.inference.backend != "lemonade"
            && (Self::is_ternary_bonsai(model)
                || Self::is_ternary_bonsai(&self.models.agent_model)
                || m.contains("tartarus")
                || self.models.agent_model.to_lowercase().contains("tartarus"))
            {
                return ("kortex".to_string(), Some("http://127.0.0.1:8001".to_string()));
            }

        // 1. Explicit cloud providers
        if m.contains("modelscope")
            || m == "qwen-max"
            || m == "qwen-plus"
            || m == "qwen-turbo"
            || (m.starts_with("qwen-") && !m.contains("gguf"))
        {
            return ("modelscope".to_string(), None);
        }
        if m.contains("claude") {
            return ("anthropic".to_string(), None);
        }
        if m.contains("gemini") {
            return ("google".to_string(), None);
        }
        if m.contains("gpt-") || m.contains("o1-") || m.contains("o3-") {
            return ("openai".to_string(), None);
        }
        if m.contains("deepseek") && !m.contains("local") && !m.contains("gguf") {
            return ("deepseek".to_string(), None);
        }

        // 2. Local / GGUF backend routing based on user setting & server state
        if self.inference.backend == "lemonade" {
            let u = std::env::var("LEMONADE_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:13305".to_string());
            return ("lemonade".to_string(), Some(u));
        }
        if self.inference.backend == "kortex" || self.inference.server_running {
            return ("kortex".to_string(), Some("http://127.0.0.1:8001".to_string()));
        }
        if self.inference.backend == "openai" {
            let url = if !self.inference.openai_url.trim().is_empty() {
                self.inference.openai_url.clone()
            } else {
                "http://127.0.0.1:8000/v1".to_string()
            };
            return ("openai".to_string(), Some(url));
        }

        if let Ok(u) = std::env::var("LEMONADE_URL") {
            if !u.trim().is_empty() {
                return ("lemonade".to_string(), Some(u));
            }
        }

        ("lemonade".to_string(), Some("http://127.0.0.1:13305".to_string()))
    }
}
