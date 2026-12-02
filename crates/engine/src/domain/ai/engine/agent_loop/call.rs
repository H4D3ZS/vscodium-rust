use super::{Flow, LoopState};
use crate::domain::ai::engine::sentient::Sentient;
use crate::domain::ai::engine::types::*;
use anyhow::{Result, anyhow};
use serde_json::{Value, json};

impl Sentient {
    pub(crate) async fn check_json_error(&self, st: &mut LoopState) -> Result<Flow> {
        let mut response = st.response.take().expect("send_request stores the response");
            // Some servers (Lemonade) return HTTP 200 with JSON error body + wrong
            // Content-Type when the prompt is too large. Detect this early.
            let content_type = response.headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            if content_type.contains("application/json") {
                let body = response.text().await.unwrap_or_default();
                let mut recovered_res: Option<reqwest::Response> = None;
                if let Ok(val) = serde_json::from_str::<Value>(&body) {
                    if let Some(error) = val.get("error") {
                        let msg = error.get("message").and_then(|m| m.as_str()).unwrap_or("");
                        let err_type = error.get("type").and_then(|t| t.as_str()).unwrap_or("");
                        if err_type.contains("exceed_context_size") || msg.contains("exceeds the available context size") {
                            println!("[AI] Context overflow detected in HTTP 200 JSON on {} ({}). Attempting recovery...", st.active_model, msg);

                            // 1. Direct fallback to Kortex llama-server on :8001 (which runs with 32k context)
                            if st.active_provider_lc == "lemonade" {
                                println!("[AI] Attempting fallback to Kortex llama-server on :8001...");
                                if let Ok(kortex_res) = self.client.post("http://127.0.0.1:8001/v1/chat/completions")
                                    .timeout(std::time::Duration::from_secs(st.timeout_secs))
                                    .json(&st.payload)
                                    .send()
                                    .await
                                {
                                    if kortex_res.status().is_success() {
                                        let ct = kortex_res.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("");
                                        if !ct.contains("application/json") {
                                            println!("[AI] Fallback to Kortex :8001 succeeded!");
                                            recovered_res = Some(kortex_res);
                                        }
                                    }
                                }
                            }

                            // 2. Emergency tool stripping & context trim retry
                            if recovered_res.is_none() {
                                println!("[AI] Emergency tool stripping and context trim retry on {}...", st.active_model);
                                if let serde_json::Value::Object(ref mut map) = st.payload {
                                    map.remove("tools");
                                    map.remove("tool_choice");
                                    let trim_budget = 4_000;
                                    st.messages = self.trim_context(std::mem::take(&mut st.messages), trim_budget).await;
                                    if let Some(first) = st.messages.first_mut() {
                                        if first.role == "system" {
                                            let curr_len = first.content.as_ref().map(|c| c.to_text().len()).unwrap_or(0);
                                            if curr_len > 800 {
                                                first.content = Some(MessageContent::Text(
                                                    format!("You are {}, a fast AI coding assistant inside the IDE. Be concise and direct.", st.active_model)
                                                ));
                                            }
                                        }
                                    }
                                    if let Some(msgs) = map.get_mut("messages") {
                                        *msgs = json!(Self::build_local_messages(
                                            &st.messages,
                                            Self::is_vision_model(&st.active_model),
                                            st.openai_compat,
                                        ));
                                    }
                                }
                                if let Ok(retry_res) = self.client.post(&st.request_url)
                                    .timeout(std::time::Duration::from_secs(st.timeout_secs))
                                    .json(&st.payload)
                                    .send()
                                    .await
                                {
                                    if retry_res.status().is_success() {
                                        let ct = retry_res.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("");
                                        if !ct.contains("application/json") {
                                            println!("[AI] Emergency trimmed retry succeeded!");
                                            recovered_res = Some(retry_res);
                                        }
                                    }
                                }
                            }

                            if recovered_res.is_none() {
                                return Err(anyhow!(
                                    "Context overflow: {}. The model's loaded context window ({}) is too small for this prompt ({} tokens). \
                                     Try: (1) reduce system prompt size, (2) use fewer tools, (3) switch to Kortex (32k context).",
                                    msg,
                                    val.get("n_ctx").and_then(|c| c.as_u64()).unwrap_or(0),
                                    val.get("n_prompt_tokens").and_then(|c| c.as_u64()).unwrap_or(0),
                                ));
                            }
                        }
                    }
                }
                if let Some(r) = recovered_res {
                    response = r;
                } else {
                    return Err(anyhow!("Server returned JSON instead of SSE stream: {}", body.chars().take(500).collect::<String>()));
                }
            }
        st.response = Some(response);
        Ok(Flow::Next)
    }

    pub(crate) async fn check_status(&self, st: &mut LoopState, request: &reqwest::RequestBuilder) -> Result<Flow> {
        let mut response = st.response.take().expect("send_request stores the response");
        response = self.retry_lemonade_v1(st, response).await?;
        response = self.handle_error_status(st, request, response).await?;
        st.response = Some(response);
        Ok(Flow::Next)
    }

    pub(crate) async fn send_request(&self, st: &mut LoopState, request: &reqwest::RequestBuilder, _iteration: usize) -> Result<Flow> {
            let mut response_result = request
                .try_clone()
                .ok_or_else(|| anyhow!("Failed to clone request builder"))?
                .json(&st.payload)
                .send()
                .await;

            // Retry for local inference (handles Lemonade model swapping into VRAM or temporary connection reset)
            if response_result.is_err() && (st.active_provider_lc == "lemonade" || st.active_provider_lc == "antigravity") {
                for attempt in 1..=4 {
                    println!("[AI] Lemonade connection pending (model warm-up/swap), retrying attempt {} in {}s...", attempt, attempt * 2);
                    tokio::time::sleep(tokio::time::Duration::from_secs(attempt * 2)).await;
                    if let Some(req_retry) = request.try_clone() {
                        let retry_res = req_retry.json(&st.payload).send().await;
                        if retry_res.is_ok() {
                            response_result = retry_res;
                            break;
                        }
                    }
                }

                // If Lemonade on :13305 is still unreachable, fall back directly to llama-server on :8001
                if response_result.is_err() && st.active_provider_lc == "lemonade" {
                    println!("[AI] Lemonade :13305 unreachable, attempting direct fallback to llama-server on http://127.0.0.1:8001/v1/chat/completions");
                    let direct_res = self.client.post("http://127.0.0.1:8001/v1/chat/completions")
                        .timeout(std::time::Duration::from_secs(st.timeout_secs))
                        .json(&st.payload)
                        .send()
                        .await;
                    if direct_res.is_ok() {
                        println!("[AI] Direct fallback to llama-server :8001 succeeded!");
                        response_result = direct_res;
                    }
                }
            }

            if response_result.is_err() && st.endpoint.contains(":1536") {
                let provider_lc = st.active_provider.to_lowercase();
                let fallback_endpoint = if provider_lc == "google" || provider_lc == "gemini" {
                    "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions".to_string()
                } else if provider_lc == "openai" {
                    "https://api.openai.com/v1/chat/completions".to_string()
                } else if provider_lc == "anthropic" {
                    "https://api.anthropic.com/v1/messages".to_string()
                } else {
                    st.endpoint.replace(":1536", ":13305")
                };

                println!("[AI] Proxy port 1536 unreachable, retrying directly on fallback: {}", fallback_endpoint);
                let mut fallback_request = self.client.post(fallback_endpoint);
                
                if provider_lc == "google" || provider_lc == "gemini" {
                    fallback_request = fallback_request.bearer_auth(&st.provider_key)
                                                         .header("x-goog-api-key", &st.provider_key);
                } else if matches!(provider_lc.as_str(), "highwayapi" | "interfaceai" | "jiekou") {
                    fallback_request = apply_highway_auth(fallback_request, &st.provider_key);
                } else if provider_lc == "lemonade" || provider_lc == "antigravity" {
                    let local_base = self.resolved_local_base(&st.req).await;
                    let k = self.local_bearer_for_base(&local_base);
                    if !k.trim().is_empty() {
                        fallback_request = fallback_request.bearer_auth(k.trim());
                    }
                } else {
                    fallback_request = fallback_request.bearer_auth(&st.provider_key);
                }

                response_result = fallback_request
                    .json(&st.payload)
                    .send()
                    .await;
            }

            let response = match response_result.map_err(|e| anyhow!("HTTP request failed: {}", e)) {
                Ok(r) => r,
                Err(e) if st.was_advisor_iteration => {
                    // Advisor model unreachable or rejected — fall back to primary model.
                    // Skip this iteration; next iteration 0 re-runs with req.model.
                    println!("[AI] Advisor model failed ({}). Falling back to primary: {}",
                        e, st.req.model);
                    // (was_advisor_iteration is re-derived at the top of the next
                    // iteration; no need to reset before `continue`.)
                    self.emit_event("ai-advisor-fallback", json!({
                        "error": e.to_string(),
                        "fallback_model": st.req.model
                    }));
                    return Ok(Flow::Continue);
                }
                Err(e) => return Err(e),
            };
        st.response = Some(response);
        Ok(Flow::Next)
    }

    pub(crate) async fn log_payload(&self, st: &mut LoopState) {
            // DEBUG: log the exact payload being sent to the server
            {
                let payload_str = serde_json::to_string(&st.payload).unwrap_or_default();
                println!("[AI] REQUEST PAYLOAD ({} chars): mode={}, model={}, tools={}, custom_grammar={}, stream={}, temperature={:?}",
                    payload_str.len(),
                    st.mode_str,
                    st.payload.get("model").and_then(|m| m.as_str()).unwrap_or(""),
                    st.payload.get("tools").and_then(|t| t.as_array()).map(|a| a.len()).unwrap_or(0),
                    st.payload.get("grammar").is_some_and(|grammar| !grammar.is_null()),
                    st.payload.get("stream").and_then(|s| s.as_bool()).unwrap_or(false),
                    st.payload.get("temperature").and_then(|t| t.as_f64()),
                );
                // Log the system prompt length
                if let Some(msgs) = st.payload.get("messages").and_then(|m| m.as_array()) {
                    for (i, msg) in msgs.iter().enumerate() {
                        if msg.get("role").and_then(|r| r.as_str()) == Some("system") {
                            let content = msg.get("content").and_then(|c| c.as_str()).unwrap_or("");
                            println!("[AI] System prompt #{}: {} chars, first 200: {}",
                                i, content.len(), content.chars().take(200).collect::<String>());
                        }
                    }
                }
            }
    }

    pub(crate) async fn build_request(&self, st: &mut LoopState) -> reqwest::RequestBuilder {
            let mut request = self
                .client
                .post(&st.request_url)
                .timeout(std::time::Duration::from_secs(st.timeout_secs));

            // Specialized handling for Anthropic headers
            if st.active_provider.to_lowercase() == "anthropic" || st.active_provider.to_lowercase() == "openmodel" {
                request = request
                    .header("x-api-key", &st.provider_key)
                    .header("anthropic-version", "2023-06-01");
            } else if st.active_provider.to_lowercase() == "google" || st.active_provider.to_lowercase() == "gemini" {
                // Google OpenAI-compat endpoint (/v1beta/openai/chat/completions) requires
                // standard Bearer auth — NOT the ?key= query param used by native endpoints.
                request = request.bearer_auth(&st.provider_key)
                                 .header("x-goog-api-key", &st.provider_key);
            } else if matches!(
                st.active_provider.to_lowercase().as_str(),
                "highwayapi" | "interfaceai" | "jiekou"
            ) {
                request = apply_highway_auth(request, &st.provider_key);
            } else if st.is_native_api {
                let local_base = self.resolved_local_base(&st.req).await;
                let k = self.local_bearer_for_base(&local_base);
                if !k.trim().is_empty() {
                    request = request.bearer_auth(k.trim());
                }
            } else if !st.provider_key.trim().is_empty() {
                // Keyless local servers (lemonade, vllm, lmstudio, …) must NOT get a
                // bare `Authorization: Bearer ` header — some reject the empty token.
                request = request.bearer_auth(&st.provider_key);
            }
        request
    }

    pub(crate) async fn resolve_target(&self, st: &mut LoopState) -> Result<()> {
            // Get session first (async)
            if st.active_provider.ends_with("(Browser)") {
                return Err(anyhow!(
                    "Browser sessions are not available in the community edition. Use an API key instead."
                ));
            }

            st.provider_key = self
                .get_key_for_provider(&st.active_provider)
                .trim()
                .to_string();
            st.endpoint = self.get_endpoint(&st.active_provider, &st.req);

            let keyless_providers = ["antigravity", "vllm", "lmstudio", "lm-studio", "lm_studio", "litellm", "lite-llm", "lite_llm", "openwebui", "webchat", "lemonade", "kortex", "llama-server", "prism"];
            let is_keyless = keyless_providers.iter().any(|p| st.active_provider.to_lowercase().starts_with(p));
            if st.provider_key.is_empty() && !is_keyless {
                return Err(anyhow!("No API key found for provider: {}. Please run 'Hunt for Working AI Keys' from the model menu, or set it in Settings.", st.active_provider));
            }

            // Send prompt to AI provider
            st.request_url = st.endpoint.clone();

            st.active_provider_lc = st.active_provider.to_lowercase();
            st.timeout_secs = if st.was_advisor_iteration {
                45 // Planner must not block the agent loop for minutes (Composer-style responsiveness)
            } else if st.active_provider_lc == "antigravity" || st.active_provider_lc == "lemonade" || st.active_provider_lc == "kortex" || st.active_provider_lc == "llama-server" || st.active_provider_lc == "prism" {
                // Local / proxy — 24/7 long generations + cold model loads. The per-chunk
                // inter-token timeout below is the real hang guard, not this cap.
                3600
            } else if st.active_provider_lc.starts_with("webchat") {
                // Headless web-chat: a browser round-trip (navigate → type → poll reply)
                // can take a few minutes, and the FIRST run also waits for a one-time
                // visible login. Give it generous head-room.
                900
            } else {
                120
            };
        Ok(())
    }

    /// Older Lemonade builds expose only `/v1/chat/completions`; retry there on 404.
    async fn retry_lemonade_v1(&self, st: &LoopState, mut response: reqwest::Response) -> Result<reqwest::Response> {
            // Lemonade fallback: cloud gates / older builds expose only
            // /v1/chat/completions instead of /api/v1/chat/completions.
            if response.status().as_u16() == 404
                && st.active_provider_lc == "lemonade"
                && st.endpoint.contains("/api/v1/chat/completions")
            {
                let alt = st.endpoint.replace("/api/v1/chat/completions", "/v1/chat/completions");
                println!("[AI] Lemonade 404 on /api/v1, retrying on {}", alt);
                let mut retry = self
                    .client
                    .post(alt)
                    .timeout(std::time::Duration::from_secs(st.timeout_secs));
                if !st.provider_key.trim().is_empty() {
                    retry = retry.bearer_auth(&st.provider_key);
                }
                response = retry
                    .json(&st.payload)
                    .send()
                    .await
                    .map_err(|e| anyhow!("Lemonade /v1 fallback failed: {}", e))?;
            }
        Ok(response)
    }

    /// Non-2xx handling: context-overflow trim, tool-less retry, or a provider error.
    async fn handle_error_status(&self, st: &mut LoopState, request: &reqwest::RequestBuilder, mut response: reqwest::Response) -> Result<reqwest::Response> {
            if !response.status().is_success() {
                let status = response.status();
                let body = response.text().await.unwrap_or_default();
                
                if status == reqwest::StatusCode::BAD_REQUEST
                    && body.to_ascii_lowercase().contains("cannot use custom grammar constraints with tools")
                {
                    return Err(anyhow!(
                        "{} rejected the tool request because it cannot combine custom grammar constraints with tools.",
                        st.active_provider
                    ));
                }

                // Lemonade returns HTTP 200 with JSON error for context overflow.
                // But this block handles non-2xx. For Lemonade, the error comes as
                // HTTP 200 — we handle that in the peek-first-chunk block below.
                let tool_unsupported_400 = status.as_u16() == 400
                    && (body.contains("does not support tools")
                        || (body.contains("tool") && body.contains("support"))
                        || body.to_lowercase().contains("tool_choice")
                        || (body.contains("tool") && body.contains("not"))
                        || (body.contains("tools") && body.contains("invalid"))
                        || (body.contains("tools") && body.contains("unsupported"))
                        || (body.contains("tool") && body.contains("failed")));

                if status.as_u16() == 400 && body.contains("exceed_context_size_error") {
                    println!(
                        "[AI] Context overflow on {} ({}). Trimming context and retrying...",
                        st.active_model, body.chars().take(200).collect::<String>()
                    );
                    let trim_budget = Self::recommended_num_ctx(&st.active_model).saturating_mul(2).saturating_mul(4) / 3;
                    st.messages = self.trim_context(std::mem::take(&mut st.messages), trim_budget.min(8_000)).await;
                    if let Some(first) = st.messages.first_mut() {
                        if first.role == "system" {
                            let curr_len = first.content.as_ref().map(|c| c.to_text().len()).unwrap_or(0);
                            if curr_len > 800 {
                                first.content = Some(MessageContent::Text(
                                    format!("You are {}, a fast AI coding assistant inside the IDE. Be concise and direct.", st.active_model)
                                ));
                            }
                        }
                    }
                    let retry_temp = if st.is_chat_mode {
                        st.req.temperature.unwrap_or(0.75)
                    } else {
                        st.req.temperature.unwrap_or(0.6)
                    };
                    Self::apply_context_retry_options(st, retry_temp);
                    response = request
                        .try_clone()
                        .ok_or_else(|| anyhow!("Failed to clone request builder"))?
                        .json(&st.payload)
                        .send()
                        .await
                        .map_err(|e| anyhow!("HTTP context-trim retry failed: {}", e))?;
                    if !response.status().is_success() {
                        let f_body = response.text().await.unwrap_or_default();
                        return Err(anyhow!("Context overflow: {}. Loaded context window exceeded.", f_body));
                    }
                } else if tool_unsupported_400 || (status.as_u16() == 400 && st.payload.get("tools").is_some() && (st.active_provider.to_lowercase() == "lemonade" || st.active_provider.to_lowercase() == "kortex" || st.active_provider.to_lowercase() == "llama-server" || st.is_local_provider))
                {
                    println!("[AI] Model {} or server failed with tools ({}). Retrying with markdown fallback...", st.active_model, body.chars().take(200).collect::<String>());
                    if let serde_json::Value::Object(ref mut map) = st.payload {
                        map.remove("tools");
                        map.remove("tool_choice");
                    }
                    response = request
                        .try_clone()
                        .ok_or_else(|| anyhow!("Failed to clone request builder"))?
                        .json(&st.payload)
                        .send()
                        .await
                        .map_err(|e| anyhow!("HTTP fallback request failed: {}", e))?;
                        
                    if !response.status().is_success() {
                        let f_status = response.status();
                        let f_body = response.text().await.unwrap_or_default();
                        return Err(anyhow!("AI Provider Error ({}): {}", f_status, f_body));
                    }
                } else {
                    return Err(anyhow!("AI Provider Error ({}): {}", status, body));
                }
            }
        Ok(response)
    }

    /// Rebuild the payload for a context-overflow retry: trimmed messages, drop
    /// tools for small models, and set a fresh num_ctx/num_predict/temperature.
    fn apply_context_retry_options(st: &mut LoopState, retry_temp: f32) {
        if let serde_json::Value::Object(ref mut map) = st.payload {
            if let Some(msgs) = map.get_mut("messages") {
                *msgs = json!(Self::build_local_messages(
                    &st.messages,
                    Self::is_vision_model(&st.active_model),
                    st.openai_compat,
                ));
            }
            if Self::is_small_model_name(&st.active_model) {
                map.remove("tools");
                map.remove("tool_choice");
            }
            let retry_ctx = Self::recommended_num_ctx(&st.active_model);
            map.insert(
                "options".to_string(),
                json!({
                    "num_ctx": retry_ctx,
                    "num_predict": 2048,
                    "temperature": retry_temp,
                }),
            );
            println!("[AI] Context retry with num_ctx={}", retry_ctx);
        }
    }
}
