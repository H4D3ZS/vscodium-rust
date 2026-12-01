use super::*;
use ::engine::domain::ai::engine::types::{
    AiRequest, ChatMessage as EngineMessage, MessageContent as EngineContent,
};

const PLAN_APPROVAL_DIRECTIVE: &str = "MANDATORY WORKFLOW: before making any file modification, write an implementation_plan.md summarizing the change and WAIT for explicit user approval in chat. Do not call write_to_file or replace_file_content until the user approves the plan.";

fn engine_message(role: &str, text: String) -> EngineMessage {
    EngineMessage {
        role: role.to_string(),
        content: Some(EngineContent::Text(text)),
        tool_calls: None,
        tool_call_id: None,
        metadata: None,
    }
}

impl HadesNativeState {
    /// Synchronously performs high-speed live web & encyclopedia research
    /// using Wikipedia OpenSearch API and DuckDuckGo Instant HTML search with a strict timeout.
    pub fn sync_perplexity_research(query: &str) -> Option<(String, String)> {
        let clean_query = query
            .replace("@Web", " ")
            .replace("@Perplexity", " ")
            .replace("@Wiki", " ")
            .replace("@Search", " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        let query_term = clean_query.trim();
        if query_term.is_empty() {
            return None;
        }

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(3500))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36")
            .danger_accept_invalid_certs(true)
            .build()
            .ok()?;

        let mut citations = Vec::new();

        // 1. Wikipedia Encyclopedia OpenSearch API
        let wiki_url = format!(
            "https://en.wikipedia.org/w/api.php?action=opensearch&search={}&limit=3&namespace=0&format=json",
            urlencoding::encode(query_term)
        );
        if let Ok(resp) = client.get(&wiki_url).send() {
            if resp.status().is_success() {
                if let Ok(json_val) = resp.json::<serde_json::Value>() {
                    if let (Some(titles), Some(snippets), Some(urls)) = (
                        json_val.get(1).and_then(|v| v.as_array()),
                        json_val.get(2).and_then(|v| v.as_array()),
                        json_val.get(3).and_then(|v| v.as_array()),
                    ) {
                        for (i, t) in titles.iter().enumerate() {
                            let title_str = t.as_str().unwrap_or("");
                            let snippet_str = snippets.get(i).and_then(|s| s.as_str()).unwrap_or("");
                            let url_str = urls.get(i).and_then(|u| u.as_str()).unwrap_or("");
                            if !url_str.is_empty() && !title_str.is_empty() && !snippet_str.is_empty() {
                                citations.push((
                                    format!("{} (Wikipedia Encyclopedia)", title_str),
                                    "en.wikipedia.org".to_string(),
                                    url_str.to_string(),
                                    snippet_str.to_string(),
                                ));
                            }
                        }
                    }
                }
            }
        }

        // 2. DuckDuckGo Instant HTML Search
        let ddg_url = format!("https://html.duckduckgo.com/html/?q={}", urlencoding::encode(query_term));
        if let Ok(resp) = client.get(&ddg_url).send() {
            if resp.status().is_success() {
                if let Ok(html) = resp.text() {
                    let re = regex::Regex::new(r#"(?s)<a\s+class="result__url"[^>]*href="([^"]+)"[^>]*>(.*?)</a>.*?<a\s+class="result__snippet"[^>]*>(.*?)</a>"#);
                    if let Ok(regex) = re {
                        // Compile the HTML-tag stripper once, not per result row.
                        let tag_re = regex::Regex::new(r"<[^>]*>").unwrap();
                        for cap in regex.captures_iter(&html).take(4) {
                            let raw_href = cap.get(1).map(|m| m.as_str()).unwrap_or("");
                            let title_raw = cap.get(2).map(|m| m.as_str()).unwrap_or("");
                            let snippet_raw = cap.get(3).map(|m| m.as_str()).unwrap_or("");

                            let clean_url = if raw_href.contains("uddg=") {
                                if let Some(pos) = raw_href.find("uddg=") {
                                    let sub = &raw_href[pos + 5..];
                                    let end = sub.find('&').unwrap_or(sub.len());
                                    urlencoding::decode(&sub[..end]).unwrap_or_else(|_| raw_href.into()).to_string()
                                } else {
                                    raw_href.to_string()
                                }
                            } else {
                                raw_href.to_string()
                            };

                            let clean_title = tag_re.replace_all(title_raw, "").trim().to_string();
                            let clean_snippet = tag_re.replace_all(snippet_raw, "").trim().to_string();

                            let domain = clean_url
                                .strip_prefix("https://")
                                .or_else(|| clean_url.strip_prefix("http://"))
                                .and_then(|rest| rest.split('/').next())
                                .unwrap_or("web")
                                .to_string();

                            if !clean_url.is_empty() && (!clean_title.is_empty() || !clean_snippet.is_empty())
                                && !citations.iter().any(|c| c.2 == clean_url) {
                                    citations.push((clean_title, domain, clean_url, clean_snippet));
                                }
                        }
                    }
                }
            }
        }

        if citations.is_empty() {
            return None;
        }

        let badge_name = if query_term.len() > 28 {
            format!("{}...", query_term.chars().take(28).collect::<String>())
        } else {
            query_term.to_string()
        };

        let mut grounding_block = format!(
            "\n\n[Perplexity Grounding Engine: Live Web & Encyclopedia Citations for \"{}\"]\n",
            query_term
        );
        for (idx, (title, domain, url, snippet)) in citations.iter().enumerate() {
            grounding_block.push_str(&format!(
                "[{}] **{}** ({})\nURL: {}\nSummary: {}\n\n",
                idx + 1, title, domain, url, snippet
            ));
        }
        grounding_block.push_str(
            "[Grounding Directive: Cite statements using [1], [2] referencing the verified sources above. Maintain absolute factual rigor.]\n"
        );

        Some((badge_name, grounding_block))
    }

    /// Sends a prompt to the agent. Returns false when nothing was sent
    /// (empty prompt, or an agent turn is already running).
    pub fn send_ai_prompt(&mut self, prompt: &str) -> bool {
        if self.acp.is_active() {
            return self.send_acp_prompt(prompt);
        }
        let trimmed = prompt.trim();
        if trimmed.is_empty() || self.chat.thinking {
            return false;
        }

        let mut user_msg = ChatMessage::user(trimmed.to_string());
        user_msg.timestamp = chrono::Local::now().format("%H:%M:%S").to_string();
        self.chat.messages.push(user_msg);
        self.sync_active_thread();

        self.chat.composer.clear();
        self.chat.thinking = true;
        self.chat.thinking_start = Some(std::time::Instant::now());

        let preamble = self.build_context_preamble(trimmed);
        let engine_messages = self.build_engine_messages(&preamble);
        let engine = self.ensure_services().state.ai.engine.clone();
        let req = self.build_ai_request(engine_messages);
        let on_chunk = super::ai_stream::start_turn_stream(&self.chat.turn);
        super::ai_stream::spawn_turn(engine, req, on_chunk, self.chat.turn.clone());
        true
    }

    /// Text prepended to the last message: the active agent profile's
    /// instructions, web grounding for `@Web`-style mentions, `@file`
    /// contents and (when enabled) the focused editor file.
    fn build_context_preamble(&mut self, trimmed: &str) -> String {
        let mut context_preamble = String::new();

        // The active agent profile's instructions lead the preamble, so a
        // "review only" profile really constrains the turn rather than being a
        // label on a settings page.
        if let Some(profile) = self
            .agent_profiles
            .iter()
            .find(|p| p.name == self.active_profile)
            .filter(|p| !p.instructions.trim().is_empty())
        {
            context_preamble.push_str(&format!(
                "[agent profile: {}]\n{}\n\n",
                profile.name,
                profile.instructions.trim()
            ));
        }

        // Perplexity Live Research & Fact Grounding (@Web, @Perplexity, @Wiki, @Search)
        let is_web_research = ["@Web", "@Perplexity", "@Wiki", "@Search"]
            .iter()
            .any(|m| trimmed.contains(m));
        if is_web_research {
            if let Some((badge_name, grounding)) = Self::sync_perplexity_research(trimmed) {
                if let Some(last_msg) = self.chat.messages.last_mut() {
                    last_msg.context.push(crate::state::agent::AttachedContext {
                        kind: "web".to_string(),
                        id: "perplexity".to_string(),
                        name: badge_name,
                        path: None,
                    });
                }
                context_preamble.push_str(&grounding);
            }
        }

        context_preamble.push_str(&self.referenced_files_block(trimmed));

        if self.vision_chat_enabled {
            if let Some(tab) = self.active_tab() {
                let head: String = tab.content().chars().take(2000).collect();
                context_preamble.push_str(&format!(
                    "\n\n[Vision Grounding: Focused Editor File: {}]\n```\n{}\n```\n",
                    tab.path, head
                ));
            }
        }
        context_preamble
    }

    /// Contents (first 4000 bytes) of every `@path` mention that resolves to a
    /// file in the workspace.
    fn referenced_files_block(&self, trimmed: &str) -> String {
        let mut out = String::new();
        for word in trimmed.split_whitespace() {
            let Some(rest) = word.strip_prefix('@') else { continue };
            if ["Web", "Perplexity", "Wiki", "Search", "Codebase", "Docs"].contains(&rest) {
                continue;
            }
            let clean_path = rest.trim_matches(|c: char| {
                !c.is_alphanumeric() && c != '.' && c != '/' && c != '\\' && c != '_'
            });
            let full_path = self.workspace.root.join(clean_path);
            if !(full_path.exists() && full_path.is_file()) {
                continue;
            }
            if let Ok(c) = std::fs::read_to_string(&full_path) {
                let snippet = if c.len() > 4000 {
                    format!("{}...\n[truncated]", &c[..4000])
                } else {
                    c
                };
                out.push_str(&format!(
                    "\n\n[Referenced File: {}]\n```\n{}\n```\n",
                    clean_path, snippet
                ));
            }
        }
        out
    }

    /// The last 20 messages (sliding window for 24/7 operation, so 8K-32K local
    /// models stay within context), mapped to engine messages with the
    /// preamble appended to the final one.
    fn build_engine_messages(&self, context_preamble: &str) -> Vec<EngineMessage> {
        let msgs = &self.chat.messages;
        let msg_slice: Vec<ChatMessage> = if msgs.len() > 20 {
            let mut slice: Vec<ChatMessage> = msgs[msgs.len() - 20..].to_vec();
            // Strict local tool templates (Qwen3.5/Qwen3.8) reject a message list
            // with no plain user turn. A tool-heavy run can leave the last-20
            // window as pure assistant/tool messages, so re-anchor the original
            // user query when the tail lost it — otherwise the whole turn 400s.
            if !slice.iter().any(|m| m.is_user) {
                if let Some(first_user) = msgs.iter().find(|m| m.is_user) {
                    slice.insert(0, first_user.clone());
                }
            }
            slice
        } else {
            msgs[..].to_vec()
        };

        let mut engine_messages: Vec<EngineMessage> = msg_slice
            .into_iter()
            .map(|m| engine_message(if m.is_user { "user" } else { "assistant" }, m.text))
            .collect();

        if !context_preamble.is_empty() {
            if let Some(EngineContent::Text(ref mut t)) =
                engine_messages.last_mut().and_then(|l| l.content.as_mut())
            {
                t.push_str(context_preamble);
            }
        }

        // Mandatory plan approval (real setting): inject the sign-off directive
        // as a system message so the agent actually gates on it.
        if self.settings.require_plan_approval
            && self.models.agent_mode != "Chat"
            && self.models.agent_mode != "Ask"
        {
            engine_messages.insert(0, engine_message("system", PLAN_APPROVAL_DIRECTIVE.to_string()));
        }
        engine_messages
    }

    /// Resolve model, provider and URL for this turn (starting the local
    /// Kortex engine first when a bundled local model is selected).
    fn build_ai_request(&mut self, engine_messages: Vec<EngineMessage>) -> AiRequest {
        let display_model = self.models.agent_model.clone();
        // Cloud models picked from a live BYOK listing carry the provider's own
        // model id — pass it through verbatim. Only local/legacy display names
        // go through the rewriting table.
        let model = match &self.models.provider {
            Some(_) => display_model.clone(),
            None => Self::resolve_ai_model_id(&display_model),
        };
        let is_bundled_local = [&model, &display_model].iter().any(|m| {
            let l = m.to_lowercase();
            l.contains("tartarus") || l.contains("escha") || Self::is_ternary_bonsai(m)
        });
        if is_bundled_local && self.inference.backend != "lemonade" {
            self.inference.backend = "kortex".to_string();
            self.ensure_kortex_server_running();
        }
        let (provider, inference_url) = self.resolve_ai_provider_and_url(&display_model);
        let mode = self.models.agent_mode.clone();
        let is_chat = mode == "Chat" || mode == "Ask";

        AiRequest {
            provider,
            model,
            messages: engine_messages,
            temperature: Some(self.settings.agent_temperature),
            autonomous: !is_chat,
            mode: Some(mode),
            cyber_mode: None,
            root_access: None,
            inference_url,
            tools: None,
            reasoning_budget: Some(self.settings.agent_reasoning_budget),
            reasoning_effort: Some(self.settings.reasoning_effort.to_lowercase()),
            reasoning_enabled: Some(self.chat.reasoning_active),
            feature: Some("Chat".to_string()),
        }
    }

    pub fn api_keys_file_path() -> PathBuf {
        let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(appdata).join("vscodium-rust").join("api_keys.json")
    }

    pub fn read_initial_api_key(json_key: &str, env_var: &str) -> String {
        if let Ok(val) = std::env::var(env_var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        if env_var == "GEMINI_API_KEY" {
            if let Ok(val) = std::env::var("GOOGLE_API_KEY") {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
        if env_var == "MODELSCOPE_API_KEY" {
            if let Ok(val) = std::env::var("MODELSCOPE_TOKEN") {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
        let p = Self::api_keys_file_path();
        if let Ok(content) = std::fs::read_to_string(&p) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(k) = v.get(json_key).and_then(|s| s.as_str()) {
                    let trimmed = k.trim();
                    if !trimmed.is_empty() {
                        return trimmed.to_string();
                    }
                }
                if json_key == "google" {
                    if let Some(k) = v.get("gemini").and_then(|s| s.as_str()) {
                        let trimmed = k.trim();
                        if !trimmed.is_empty() {
                            return trimmed.to_string();
                        }
                    }
                }
                if json_key == "modelscope" {
                    if let Some(k) = v.get("modelscope_api_key").and_then(|s| s.as_str()) {
                        let trimmed = k.trim();
                        if !trimmed.is_empty() {
                            return trimmed.to_string();
                        }
                    }
                }
            }
        }
        String::new()
    }

    pub fn set_and_save_api_key(&mut self, provider: &str, key: String) {
        let trimmed = key.trim().to_string();
        let (env_var, json_key) = match provider.to_lowercase().as_str() {
            "anthropic" | "claude" => ("ANTHROPIC_API_KEY", "anthropic"),
            "openai" | "gpt" => ("OPENAI_API_KEY", "openai"),
            "google" | "gemini" => ("GEMINI_API_KEY", "google"),
            "deepseek" => ("DEEPSEEK_API_KEY", "deepseek"),
            "modelscope" | "qwen" => ("MODELSCOPE_API_KEY", "modelscope"),
            _ => ("OPENAI_API_KEY", "openai"),
        };

        match json_key {
            "anthropic" => self.models.anthropic_key = trimmed.clone(),
            "openai" => self.models.openai_key = trimmed.clone(),
            "google" => self.models.gemini_key = trimmed.clone(),
            "deepseek" => self.models.deepseek_key = trimmed.clone(),
            "modelscope" => self.models.modelscope_key = trimmed.clone(),
            _ => {}
        }

        std::env::set_var(env_var, &trimmed);
        if json_key == "google" {
            std::env::set_var("GOOGLE_API_KEY", &trimmed);
        }
        if json_key == "modelscope" {
            std::env::set_var("MODELSCOPE_TOKEN", &trimmed);
        }

        let p = Self::api_keys_file_path();
        let mut json_obj = if let Ok(content) = std::fs::read_to_string(&p) {
            serde_json::from_str::<serde_json::Value>(&content).unwrap_or_else(|_| serde_json::json!({}))
        } else {
            serde_json::json!({})
        };

        if let Some(map) = json_obj.as_object_mut() {
            map.insert(json_key.to_string(), serde_json::Value::String(trimmed));
            if json_key == "google" {
                map.insert("gemini".to_string(), serde_json::Value::String(self.models.gemini_key.clone()));
            }
            if json_key == "modelscope" {
                map.insert("modelscope_api_key".to_string(), serde_json::Value::String(self.models.modelscope_key.clone()));
            }
        }

        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(formatted) = serde_json::to_string_pretty(&json_obj) {
            let _ = std::fs::write(&p, formatted);
        }
    }

    pub fn remove_and_save_api_key(&mut self, provider: &str) {
        let (env_var, json_key) = match provider.to_lowercase().as_str() {
            "anthropic" | "claude" => ("ANTHROPIC_API_KEY", "anthropic"),
            "openai" | "gpt" => ("OPENAI_API_KEY", "openai"),
            "google" | "gemini" => ("GEMINI_API_KEY", "google"),
            "deepseek" => ("DEEPSEEK_API_KEY", "deepseek"),
            "modelscope" | "qwen" => ("MODELSCOPE_API_KEY", "modelscope"),
            _ => ("OPENAI_API_KEY", "openai"),
        };

        match json_key {
            "anthropic" => self.models.anthropic_key.clear(),
            "openai" => self.models.openai_key.clear(),
            "google" => self.models.gemini_key.clear(),
            "deepseek" => self.models.deepseek_key.clear(),
            "modelscope" => self.models.modelscope_key.clear(),
            _ => {}
        }

        std::env::remove_var(env_var);
        if json_key == "google" {
            std::env::remove_var("GOOGLE_API_KEY");
        }
        if json_key == "modelscope" {
            std::env::remove_var("MODELSCOPE_TOKEN");
        }

        let p = Self::api_keys_file_path();
        if let Ok(content) = std::fs::read_to_string(&p) {
            if let Ok(mut json_obj) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(map) = json_obj.as_object_mut() {
                    map.remove(json_key);
                    if json_key == "google" {
                        map.remove("gemini");
                    }
                    if json_key == "modelscope" {
                        map.remove("modelscope_api_key");
                    }
                }
                if let Ok(formatted) = serde_json::to_string_pretty(&json_obj) {
                    let _ = std::fs::write(&p, formatted);
                }
            }
        }
    }
}
