use super::*;

#[derive(Clone)]
pub struct ModelState {
    // AI Agent (Cursor-like) state
    pub agent_mode: String,
    pub agent_model: String,
    pub available: Vec<String>,
    pub disk_models: std::collections::HashSet<String>,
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
        let disk_models = local_models.iter().cloned().collect();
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
            disk_models,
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

/// Display-name -> engine model id. A name matches when it equals one of
/// `names` (ASCII case-insensitive) or, if set, contains `contains` (lowercased).
struct ModelAlias {
    names: &'static [&'static str],
    contains: &'static str,
    target: &'static str,
}

impl ModelAlias {
    fn matches(&self, m: &str) -> bool {
        self.names.iter().any(|n| m.eq_ignore_ascii_case(n))
            || (!self.contains.is_empty() && m.to_lowercase().contains(self.contains))
    }
}

fn alias_target(table: &[ModelAlias], m: &str) -> Option<String> {
    table.iter().find(|a| a.matches(m)).map(|a| a.target.to_string())
}

const MODEL_ALIASES: &[ModelAlias] = &[
    ModelAlias { names: &["claude 3.5 sonnet", "claude-3.5-sonnet"], contains: "", target: "claude-3-5-sonnet-20241022" },
    ModelAlias { names: &["claude 3.7 sonnet", "claude-3.7-sonnet"], contains: "", target: "claude-3-7-sonnet-20250219" },
    ModelAlias { names: &["gemini 1.5 pro", "gemini-1.5-pro"], contains: "", target: "gemini-1.5-pro" },
    ModelAlias { names: &["gemini 2.0 flash", "gemini-2.0-flash"], contains: "", target: "gemini-2.0-flash" },
    ModelAlias { names: &["gpt-4o"], contains: "", target: "gpt-4o" },
    ModelAlias { names: &["gpt-4o-mini"], contains: "", target: "gpt-4o-mini" },
    ModelAlias { names: &["deepseek v3", "deepseek-v3"], contains: "", target: "deepseek-chat" },
    ModelAlias { names: &["deepseek r1", "deepseek-r1"], contains: "", target: "deepseek-reasoner" },
    ModelAlias { names: &["qwen 2.5 coder (modelscope)", "qwen-2.5-coder-32b", "qwen2.5-coder-32b", "qwen 2.5 coder 32b"], contains: "", target: "Qwen/Qwen2.5-Coder-32B-Instruct" },
    ModelAlias { names: &["qwen max (modelscope)", "qwen max", "qwen-max"], contains: "", target: "qwen-max" },
    ModelAlias { names: &["qwen plus (modelscope)", "qwen plus", "qwen-plus"], contains: "", target: "qwen-plus" },
    ModelAlias { names: &["qwen turbo (modelscope)", "qwen turbo", "qwen-turbo"], contains: "", target: "qwen-turbo" },
    ModelAlias { names: &["qwen 3.8 turbo fable", "qwen 3.8 turbo", "qwen 3.8 fable", "qwen 3.8 mtp", "qwen 3.8 cold fusion", "davidau qwen 3.8", "qwen3.8-27b-turbo-fable"], contains: "turbo-fable", target: "Qwen3.8-27B-TURBO-Fable-Cold-Fusion-735-882-Heretic-Uncensored-NEO-CODER-MAX-MTP.gguf" },
    ModelAlias { names: &["cyberpal", "cyberpal 2.0", "cyberpal 20b", "cyberpal-20b", "cyberpal2.0-20b"], contains: "cyberpal", target: "CyberPal2.0-20B-Threat-Management-SecOps.gguf" },
    ModelAlias { names: &["qwen 3.8 27b", "qwen 3.8 · lemonade", "qwen 3.8", "qwen3.8", "qwen-3.8-27b", "qwen 3.8 27b cyber agentic", "qwen 3.8 cyber", "qwen 3.8 uncensored"], contains: "", target: "Qwen3.8-27B-Uncensored-Cyber-IQ4_XS-imatrix-fromq8.gguf" },
    ModelAlias { names: &["qwen 0.5b", "qwen 0.5b · lemonade", "qwen 0.8b", "hades 0.5b", "qwen-0.5b-featherweight", "tartarus", "tartarus 0.5b", "tartarus reflex", "tartarus-0.5b-reflex", "tartarus_0.5b_reflex_merged", "tartarus_0.5b_reflex_merged-q8_0.gguf"], contains: "tartarus", target: "tartarus_0.5b_reflex_merged-Q8_0.gguf" },
    ModelAlias { names: &["qwen 3.5 4b", "qwen 3.5 · lemonade", "qwen 3.5", "qwen3.5", "qwen-3.5-4b"], contains: "", target: "Qwen3.5-4B-GGUF-Q5_K_M" },
    ModelAlias { names: &["qwen 3.8 35b", "qwen 3.8 35b a3b", "qwen 3.8 35b · lemonade", "qwen3.8-35b-a3b", "qwen3.8-35b-a3b-distill", "qwen 3.8 35b a3b distill", "qwen3.8-35b"], contains: "", target: "Qwen3.8-35B-A3B-Q4_K_M.gguf" },
];

const LATE_MODEL_ALIASES: &[ModelAlias] = &[
    ModelAlias { names: &["qwen 3.8 27b (modelscope)", "qwen 3.8 (modelscope)"], contains: "", target: "Qwen/Qwen3.8-27B" },
    ModelAlias { names: &["qwen 3.5 35b (modelscope)"], contains: "", target: "Qwen/Qwen3.5-35B-A3B" },
    ModelAlias { names: &["deepseek v4 pro (modelscope)"], contains: "", target: "deepseek-ai/DeepSeek-V4-Pro" },
    ModelAlias { names: &["deepseek v4.1 flash (modelscope)"], contains: "", target: "deepseek-ai/DeepSeek-V4.1-Flash" },
    ModelAlias { names: &["deepseek v3 (modelscope)"], contains: "", target: "deepseek-ai/DeepSeek-V3" },
    ModelAlias { names: &["deepseek r1 (modelscope)"], contains: "", target: "deepseek-ai/DeepSeek-R1" },
];

impl HadesNativeState {
    pub fn toggle_model_picker(&mut self) {
        self.chat.model_picker_open = !self.chat.model_picker_open;
        if self.chat.model_picker_open {
            self.chat.mode_picker_open = false;
            self.chat.context_picker_open = false;
        }
    }

    pub fn toggle_mode_picker(&mut self) {
        self.chat.mode_picker_open = !self.chat.mode_picker_open;
        if self.chat.mode_picker_open {
            self.chat.model_picker_open = false;
            self.chat.context_picker_open = false;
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
        if let Some(id) = alias_target(MODEL_ALIASES, m) {
            return id;
        }
        let is_escha = m.eq_ignore_ascii_case("escha 35b")
            || m.eq_ignore_ascii_case("escha 35b abliterated")
            || m.eq_ignore_ascii_case("escha 35b deep reasoning")
            || m.eq_ignore_ascii_case("escha 35b · lemonade")
            || m.eq_ignore_ascii_case("escha 35b abliterated (qwen3.6-35b-a3b rocmfp2)")
            || m.eq_ignore_ascii_case("escha")
            || (m.contains("escha") && !m.ends_with(".gguf"));
        if is_escha {
            return "Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf".to_string();
        }
        if Self::is_ternary_bonsai(m) {
            return "Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf".to_string();
        }
        alias_target(LATE_MODEL_ALIASES, m).unwrap_or_else(|| m.to_string())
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
