use super::*;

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

        let now = chrono::Local::now().format("%H:%M:%S").to_string();

        // 1. Add user message
        let mut user_msg = ChatMessage::user(trimmed.to_string());
        user_msg.timestamp = now.clone();
        self.chat.messages.push(user_msg);
        self.sync_active_thread();

        self.chat.composer.clear();
        self.chat.thinking = true;
        self.chat.thinking_start = Some(std::time::Instant::now());

        // 2. Scan for @file mentions and resolve content
        let mut context_preamble = String::new();

        // 2·0. The active agent profile's instructions lead the preamble, so a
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

        // 2a. Perplexity Live Research & Fact Grounding (triggered by @Web, @Perplexity, @Wiki, @Search)
        let is_web_research = trimmed.contains("@Web")
            || trimmed.contains("@Perplexity")
            || trimmed.contains("@Wiki")
            || trimmed.contains("@Search");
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

        for word in trimmed.split_whitespace() {
            if let Some(rest) = word.strip_prefix('@') {
                if rest == "Web" || rest == "Perplexity" || rest == "Wiki" || rest == "Search" || rest == "Codebase" || rest == "Docs" {
                    continue;
                }
                let clean_path = rest.trim_matches(|c: char| {
                    !c.is_alphanumeric() && c != '.' && c != '/' && c != '\\' && c != '_'
                });
                let full_path = self.workspace.root.join(clean_path);
                if full_path.exists() && full_path.is_file() {
                    if let Ok(c) = std::fs::read_to_string(&full_path) {
                        let snippet = if c.len() > 4000 {
                            format!("{}...\n[truncated]", &c[..4000])
                        } else {
                            c
                        };
                        context_preamble.push_str(&format!(
                            "\n\n[Referenced File: {}]\n```\n{}\n```\n",
                            clean_path, snippet
                        ));
                    }
                }
            }
        }

        if self.vision_chat_enabled {
            if let Some(tab) = self.active_tab() {
                let path = tab.path.clone();
                let snippet = tab.content();
                let head: String = snippet.chars().take(2000).collect();
                context_preamble.push_str(&format!(
                    "\n\n[Vision Grounding: Focused Editor File: {}]\n```\n{}\n```\n",
                    path, head
                ));
            }
        }

        // 3. Prepare conversation history for backend Sentient engine
        // Sliding-window context bounding for 24/7 continuous operation:
        // Keep at most the last 20 messages to ensure local models (8K-32K) stay within context limits.
        let msg_slice: Vec<ChatMessage> = if self.chat.messages.len() > 20 {
            let mut slice: Vec<ChatMessage> = self.chat.messages[self.chat.messages.len() - 20..].to_vec();
            // Strict local tool templates (Qwen3.5/Qwen3.8) reject a message list
            // with no plain user turn. A tool-heavy run can leave the last-20
            // window as pure assistant/tool messages, so re-anchor the original
            // user query when the tail lost it — otherwise the whole turn 400s.
            if !slice.iter().any(|m| m.is_user) {
                if let Some(first_user) = self.chat.messages.iter().find(|m| m.is_user) {
                    slice.insert(0, first_user.clone());
                }
            }
            slice
        } else {
            self.chat.messages[..].to_vec()
        };

        let mut engine_messages: Vec<::engine::domain::ai::engine::types::ChatMessage> =
            Vec::new();
        for msg in msg_slice {
            let role = if msg.is_user {
                "user".to_string()
            } else {
                "assistant".to_string()
            };
            let content = msg.text.clone();
            engine_messages.push(::engine::domain::ai::engine::types::ChatMessage {
                role,
                content: Some(
                    ::engine::domain::ai::engine::types::MessageContent::Text(content),
                ),
                tool_calls: None,
                tool_call_id: None,
                metadata: None,
            });
        }

        if !context_preamble.is_empty() {
            if let Some(last) = engine_messages.last_mut() {
                if let Some(::engine::domain::ai::engine::types::MessageContent::Text(
                    ref mut t,
                )) = last.content
                {
                    t.push_str(&context_preamble);
                }
            }
        }

        // Mandatory plan approval (real setting): inject the sign-off directive
        // as a system message so the agent actually gates on it.
        if self.settings.require_plan_approval
            && self.models.agent_mode != "Chat"
            && self.models.agent_mode != "Ask"
        {
            engine_messages.insert(
                0,
                ::engine::domain::ai::engine::types::ChatMessage {
                    role: "system".to_string(),
                    content: Some(
                        ::engine::domain::ai::engine::types::MessageContent::Text(
                            "MANDATORY WORKFLOW: before making any file modification, write an implementation_plan.md summarizing the change and WAIT for explicit user approval in chat. Do not call write_to_file or replace_file_content until the user approves the plan.".to_string(),
                        ),
                    ),
                    tool_calls: None,
                    tool_call_id: None,
                    metadata: None,
                },
            );
        }

        let engine = self.ensure_services().state.ai.engine.clone();
        let display_model = self.models.agent_model.clone();
        // Cloud models picked from a live BYOK listing carry the provider's own
        // model id — pass it through verbatim. Only local/legacy display names
        // go through the rewriting table.
        let model = match &self.models.provider {
            Some(_) => display_model.clone(),
            None => Self::resolve_ai_model_id(&display_model),
        };
        if (model.to_lowercase().contains("tartarus")
            || display_model.to_lowercase().contains("tartarus")
            || model.to_lowercase().contains("escha")
            || display_model.to_lowercase().contains("escha")
            || Self::is_ternary_bonsai(&model)
            || Self::is_ternary_bonsai(&display_model))
            && self.inference.backend != "lemonade" {
                self.inference.backend = "kortex".to_string();
                self.ensure_kortex_server_running();
            }
        let (provider, inference_url) = self.resolve_ai_provider_and_url(&display_model);
        let mode = self.models.agent_mode.clone();
        let reasoning_enabled = self.chat.reasoning_active;
        let is_chat = mode == "Chat" || mode == "Ask";

        let req = ::engine::domain::ai::engine::types::AiRequest {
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
            reasoning_effort: Some(
                self.settings.reasoning_effort.to_lowercase(),
            ),
            reasoning_enabled: Some(reasoning_enabled),
            feature: Some("Chat".to_string()),
        };

        // 4. Initialize AI turn state
        let turn = self.chat.turn.clone();
        {
            if let Ok(mut t) = turn.lock() {
                t.reset();
            }
        }

        let streamed_content = turn.lock().unwrap_or_else(|e| e.into_inner()).streamed_content.clone();
        let streamed_thoughts = turn.lock().unwrap_or_else(|e| e.into_inner()).streamed_thoughts.clone();
        let tool_calls = turn.lock().unwrap_or_else(|e| e.into_inner()).tool_calls.clone();
        let live_tokens_count = turn.lock().unwrap_or_else(|e| e.into_inner()).live_tokens_count.clone();
        let live_tokens_per_sec = turn.lock().unwrap_or_else(|e| e.into_inner()).live_tokens_per_sec.clone();
        let live_elapsed_secs = turn.lock().unwrap_or_else(|e| e.into_inner()).live_elapsed_secs.clone();
        let live_mtp_rate = turn.lock().unwrap_or_else(|e| e.into_inner()).live_mtp_rate.clone();
        let final_metrics = turn.lock().unwrap_or_else(|e| e.into_inner()).final_metrics.clone();

        let in_thinking = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let on_chunk = Some(Arc::new(move |chunk: &str| {
            if chunk.is_empty() {
                return;
            }

            // 1. Intercept [METRICS:{...}]
            if let Some(start_pos) = chunk.find("[METRICS:") {
                if let Some(end_pos) = chunk[start_pos..].find(']') {
                    let json_str = &chunk[start_pos + 9..start_pos + end_pos];
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) {
                        let pred_tps = v.get("predicted_per_second").and_then(|x| x.as_f64());
                        let pred_n = v.get("predicted_n").and_then(|x| x.as_u64()).map(|n| n as usize);
                        let pred_ms = v.get("predicted_ms").and_then(|x| x.as_f64());
                        let prompt_tps = v.get("prompt_per_second").and_then(|x| x.as_f64());
                        let prompt_ms = v.get("prompt_ms").and_then(|x| x.as_f64());
                        let cache_n = v.get("cache_n").and_then(|x| x.as_u64()).map(|n| n as usize);
                        let draft_n = v.get("draft_n").and_then(|x| x.as_u64()).map(|n| n as usize);
                        let draft_accepted = v.get("draft_n_accepted").and_then(|x| x.as_u64()).map(|n| n as usize);
                        let mtp_rate = if let (Some(acc), Some(d)) = (draft_accepted, draft_n) {
                            if d > 0 { Some((acc as f64 / d as f64) * 100.0) } else { None }
                        } else { None };

                        if let Some(tps) = pred_tps {
                            if let Ok(mut s) = live_tokens_per_sec.lock() { *s = tps; }
                        }
                        if let Some(rate) = mtp_rate {
                            if let Ok(mut m) = live_mtp_rate.lock() { *m = Some(rate); }
                        }
                        if let Some(n) = pred_n {
                            if let Ok(mut c) = live_tokens_count.lock() { *c = n; }
                        }

                        let metrics = TokenMetrics {
                            predicted_per_second: pred_tps,
                            predicted_tokens: pred_n,
                            predicted_ms: pred_ms,
                            prompt_per_second: prompt_tps,
                            prompt_ms,
                            cache_n,
                            draft_tokens: draft_n,
                            draft_accepted,
                            mtp_acceptance_rate: mtp_rate,
                        };
                        if let Ok(mut fm) = final_metrics.lock() {
                            *fm = Some(metrics);
                        }
                    }
                }
                return;
            }

            // 2. Intercept [STREAM_STATS:{...}]
            if let Some(start_pos) = chunk.find("[STREAM_STATS:") {
                if let Some(end_pos) = chunk[start_pos..].find(']') {
                    let json_str = &chunk[start_pos + 14..start_pos + end_pos];
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) {
                        if let Some(cnt) = v.get("tokens").and_then(|x| x.as_u64()) {
                            if let Ok(mut c) = live_tokens_count.lock() { *c = cnt as usize; }
                        }
                        if let Some(tps) = v.get("tps").and_then(|x| x.as_f64()) {
                            if let Ok(mut s) = live_tokens_per_sec.lock() { *s = tps; }
                        }
                        if let Some(el) = v.get("elapsed").and_then(|x| x.as_f64()) {
                            if let Ok(mut e) = live_elapsed_secs.lock() { *e = el; }
                        }
                    }
                }
                return;
            }

            // 3. Intercept [TOOL_START:{...}]
            if let Some(start_pos) = chunk.find("[TOOL_START:") {
                if let Some(end_pos) = chunk[start_pos..].find(']') {
                    let json_str = &chunk[start_pos + 12..start_pos + end_pos];
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) {
                        let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        let args = v.get("args").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        if !name.is_empty() {
                            if let Ok(mut tc) = tool_calls.lock() {
                                tc.push(ChatToolCall {
                                    name,
                                    args,
                                    output: None,
                                    completed: false,
                                    duration_ms: None,
                                });
                            }
                        }
                    }
                }
                return;
            }

            // 4. Intercept [TOOL_END:{...}]
            if let Some(start_pos) = chunk.find("[TOOL_END:") {
                if let Some(end_pos) = chunk[start_pos..].find(']') {
                    let json_str = &chunk[start_pos + 10..start_pos + end_pos];
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) {
                        let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("");
                        if let Ok(mut tc) = tool_calls.lock() {
                            if let Some(tool) = tc.iter_mut().rev().find(|t| t.name == name && !t.completed) {
                                tool.completed = true;
                            }
                        }
                    }
                }
                return;
            }

            // 5. Stateful thinking tags & reasoning extraction
            let mut remaining = chunk;
            while !remaining.is_empty() {
                if in_thinking.load(std::sync::atomic::Ordering::SeqCst) {
                    if let Some(end_pos) = remaining.find("</think>") {
                        let thought_part = &remaining[..end_pos];
                        if !thought_part.is_empty() {
                            append_capped(&streamed_thoughts, thought_part, THOUGHT_BUF_CAP);
                        }
                        in_thinking.store(false, std::sync::atomic::Ordering::SeqCst);
                        remaining = &remaining[end_pos + 8..];
                    } else {
                        append_capped(&streamed_thoughts, remaining, THOUGHT_BUF_CAP);
                        break;
                    }
                } else {
                    if let Some(start_pos) = remaining.find("<think>") {
                        let content_part = &remaining[..start_pos];
                        if !content_part.is_empty() {
                            append_capped(&streamed_content, content_part, STREAM_BUF_CAP);
                        }
                        in_thinking.store(true, std::sync::atomic::Ordering::SeqCst);
                        remaining = &remaining[start_pos + 7..];
                    } else {
                        append_capped(&streamed_content, remaining, STREAM_BUF_CAP);
                        break;
                    }
                }
            }
        }) as Arc<dyn Fn(&str) + Send + Sync>);

        // 5. Spawn autonomous loop execution on background thread with Tokio runtime
        let turn_clone = turn.clone();
        std::thread::Builder::new()
            .name("ai-autonomous-loop".to_string())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();

                let now = chrono::Local::now().format("%H:%M:%S").to_string();

                if let Ok(rt) = rt {
                    let result = rt.block_on(async { engine.autonomous_loop(req, on_chunk).await });

                    if let Ok(mut t) = turn_clone.lock() {
                        t.is_running = false;
                        let thoughts = t
                            .streamed_thoughts
                            .lock()
                            .map(|s| s.clone())
                            .unwrap_or_default();
                        let tool_calls =
                            t.tool_calls.lock().map(|tc| tc.clone()).unwrap_or_default();
                        let token_metrics =
                            t.final_metrics.lock().ok().and_then(|m| m.clone());

                        let final_msg = match result {
                            Ok(content) => {
                                let stream_txt = t
                                    .streamed_content
                                    .lock()
                                    .map(|s| s.clone())
                                    .unwrap_or_default();
                                let text = if content.trim().is_empty() {
                                    stream_txt
                                } else {
                                    content
                                };
                                let mut msg = ChatMessage::assistant(text);
                                msg.thoughts = if thoughts.trim().is_empty() {
                                    None
                                } else {
                                    Some(thoughts)
                                };
                                msg.tool_calls = tool_calls;
                                msg.token_metrics = token_metrics;
                                msg.timestamp = now;
                                msg
                            }
                            Err(e) => {
                                let err_str = e.to_string();
                                let advice = if err_str.contains("refused")
                                    || err_str.contains("connect")
                                    || err_str.contains("error sending request")
                                    || err_str.contains("timeout")
                                {
                                    "\nTip: Local models are prioritized. Verify Lemonade daemon on 127.0.0.1:13305 or llama-server on :8001 and allow GPU VRAM loading."
                                } else {
                                    ""
                                };
                                let mut msg =
                                    ChatMessage::assistant(format!("[Local AI notice]: {err_str}{advice}"));
                                msg.timestamp = now;
                                msg
                            }
                        };

                        if let Ok(mut fin) = t.finished_turn.lock() {
                            *fin = Some(final_msg);
                        }
                    }
                }
            })
            .expect("Failed to spawn ai agent loop thread");

        true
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
