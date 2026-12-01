use super::{sub, Flow, LoopState, ToolRun};
use crate::domain::ai::engine::autonomous::*;
use crate::domain::ai::engine::sentient::{Sentient, LOCAL_ESSENTIAL_TOOLS};
use crate::domain::ai::engine::streaming::push_chat_stream;
use crate::domain::ai::engine::types::*;
use crate::domain::safe_io::drain_front_to_cap;
use anyhow::{anyhow, Result};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl Sentient {

    pub(crate) async fn force_tool_choice(&self, st: &mut LoopState) {
            // Force tool use for local models on the native /api path (llama.cpp / Lemonade)
            // — prevents them from outputting code as plain text instead of tool calls.
            // Skip for small models (<14B) — they can't reliably produce tool calls
            // when forced, and will output text instead. Let them use native calling
            // naturally or fall back to JSON text parsing.
            // Use a 14B threshold here (not 7B) because forced tool_choice with
            // 31 tool schemas overwhelms models under ~14B params.
            let forced_tool_choice = st.is_native_api && !st.tools.is_empty() && !st.is_chat_mode
                && st.supports_native_tools_payload
                // Once we've seen this model ignore native tool calling, forcing
                // tool_choice=required just makes it emit malformed calls.
                && !st.force_text_tool_protocol
                // Never force a tool on a conversational/knowledge-only turn.
                && !st.is_knowledge_only;
            if forced_tool_choice {
                let param_count = Self::parse_model_param_count(&st.active_model.to_lowercase()).unwrap_or(0);
                if st.prompt_demands_action && (param_count >= 14 || st.active_model.to_lowercase().contains("14b") || st.active_model.to_lowercase().contains("15b")) {
                    if st.active_provider.to_lowercase() == "lemonade"
                        || st.active_provider.to_lowercase() == "kortex"
                        || st.active_provider.to_lowercase() == "llama-server"
                        || st.active_provider.to_lowercase() == "llamaserver"
                        || st.active_provider.to_lowercase() == "prism"
                    {
                        st.payload["tool_choice"] = json!("auto");
                    } else {
                        st.payload["tool_choice"] = json!("required");
                    }
                    println!("[AI] Set tool_choice for model {} (provider: {}, tools: {}, params: {}B)", st.active_model, st.active_provider, st.tools.len(), param_count);
                } else {
                    st.payload["tool_choice"] = json!("auto");
                    println!("[AI] Using tool_choice=auto for model {} (provider: {}, tools: {}, params: {}B)", st.active_model, st.active_provider, st.tools.len(), param_count);
                }
            }

            if st.active_provider.to_lowercase() == "lemonade" {
                let (local_temp, _, _) = Self::local_sampling(
                    &st.active_model,
                    st.is_chat_mode,
                    st.req.temperature,
                );
                let local_predict = Self::local_num_predict(&st.active_model, st.is_chat_mode);
                if !st.openai_compat {
                    Self::ensure_native_payload(&mut st.payload, &st.active_model, local_temp, local_predict);
                }
            }
    }

    pub(crate) async fn inject_tools(&self, st: &mut LoopState) -> Result<()> {
            // Always inject tools for local backends — even small models need
            // tool schemas so the model knows what tools exist. The
            // supports_native_tools_payload flag only controls tool_choice,
            // not whether tools are present in the payload.
            let tools_to_inject = !st.tools.is_empty() && !st.is_chat_mode && (
                st.supports_native_tools_payload || st.is_native_api
            );
            if tools_to_inject {
                if st.active_provider.to_lowercase() == "anthropic" || st.active_provider.to_lowercase() == "openmodel" {
                    // Anthropic and OpenModel expect: { name, description, input_schema }
                    // Tools may be in OpenAI format { type: "function", function: { name, ... } }
                    // or flat format { name, description, ... } (from MCP injection).
                    let anthropic_tools: Vec<Value> = st.tools.iter().filter_map(|t| {
                        // Extract name from either format
                        let name = t.get("function").and_then(|f| f.get("name")).and_then(|n| n.as_str())
                            .or_else(|| t.get("name").and_then(|n| n.as_str()));
                        let desc = t.get("function").and_then(|f| f.get("description")).and_then(|d| d.as_str())
                            .or_else(|| t.get("description").and_then(|d| d.as_str()));
                        let schema = t.get("function").and_then(|f| f.get("parameters"))
                            .or_else(|| t.get("input_schema"))
                            .or_else(|| t.get("parameters"));
                        let name = name?;
                        Some(json!({
                            "name": name,
                            "description": desc.unwrap_or(""),
                            "input_schema": schema.unwrap_or(&json!({"type": "object", "properties": {}}))
                        }))
                    }).collect();
                    // OpenModel has built-in web_search tools (web_search_20250305, web_search_20260209).
                    // Sending our own web_search causes "unknown variant" errors.
                    let anthropic_tools: Vec<Value> = if st.active_provider.to_lowercase() == "openmodel" {
                        anthropic_tools.into_iter().filter(|t| {
                            let name = t.get("name").and_then(|n| n.as_str()).unwrap_or("");
                            !name.starts_with("web_search") && !name.starts_with("crawl")
                        }).collect()
                    } else {
                        anthropic_tools
                    };
                    st.payload["tools"] = json!(anthropic_tools);
                    if st.active_provider.to_lowercase() == "anthropic" || st.active_provider.to_lowercase() == "openmodel" {
                        st.payload["system"] = json!(st.system_blocks);
                    }

                    if !st.turn_tools.is_empty() {
                        // Cache the (stable) tool catalog: marking the LAST tool with
                        // cache_control caches the entire tools array, so iterations 2..N of
                        // the loop read ~thousands of schema tokens from cache at ~0.1x cost.
                        let mut cached_tools = st.turn_tools.clone();
                        if let Some(last) = cached_tools.last_mut() {
                            last["cache_control"] = json!({ "type": "ephemeral" });
                        }
                        st.payload["tools"] = json!(cached_tools);
                        // OpenModel's Anthropic API rejects tool_choice entirely
                        if st.active_provider.to_lowercase() != "openmodel" {
                            st.payload["tool_choice"] = json!("auto");
                        }
                    }
                } else {
                    // Normalize to OpenAI {type:"function", function:{...}} format.
                    // Flat tool objects (e.g. from MCP injection) cause 400s on cloud APIs.
                    let normalized: Vec<Value> = st.tools.iter().map(|t| {
                        if t.get("type").and_then(|v| v.as_str()) == Some("function") {
                            t.clone()
                        } else {
                            json!({"type": "function", "function": t})
                        }
                    }).collect();
                    st.payload["tools"] = json!(normalized);

                    // Kortex harness (opt-in, KORTEX_HARNESS=1): for local models,
                    // fold the long tail of tool schemas into a compact Hermes
                    // signature block + `expand` tool so a big catalog fits a
                    // small n_ctx. No-op unless the env flag is set.
                    if st.is_native_api {
                        let mut hcfg = crate::kortex_harness::HarnessConfig::from_env();
                        // Default grammar-constrained tool-call JSON ON for the
                        // local/native backend (this branch is `is_native_api`
                        // only). A GBNF grammar forces a small model to emit a
                        // well-formed tool call instead of mangling or
                        // hallucinating the JSON — the single biggest reliability
                        // lever for local tool use. llama.cpp / Lemonade honour
                        // the `grammar` field; cloud requests never reach here.
                        // Still overridable with KORTEX_HARNESS_GRAMMAR=0.
                        hcfg.constrain_grammar =
                            crate::domain::ai::env_flag::on("KORTEX_HARNESS_GRAMMAR", true);
                        if hcfg.enabled {
                            let rpt = crate::kortex_harness::compress_openai_request(&mut st.payload, &hcfg);
                            if rpt.applied {
                                println!(
                                    "[AI] kortex-harness: {} tools -> {} inline + {} compacted (~{} tok saved)",
                                    rpt.tools_in, rpt.tools_inline_out, rpt.tools_compacted, rpt.saved()
                                );
                            }
                        }
                    }
                    // Don't set tool_choice for OpenModel — its Anthropic-compatible API
                    // doesn't accept string values like "auto" or "required".
                    if st.active_provider.to_lowercase() != "openmodel" {
                        st.payload["tool_choice"] = json!("auto");
                    }
                }
            }
        Ok(())
    }

    pub(crate) async fn adapt_local_tools(&self, st: &mut LoopState) {
            // Local backends share payload construction, tool_choice, and auth.
            st.is_native_api = st.active_provider.to_lowercase() == "antigravity"
                || st.active_provider.to_lowercase() == "lemonade"
                || st.active_provider.to_lowercase() == "kortex"
                || st.active_provider.to_lowercase() == "llama-server"
                || st.active_provider.to_lowercase() == "llamaserver"
                || st.active_provider.to_lowercase() == "prism";
            // All non-small local models support native OpenAI-style tool calls.
            // Previously this was gated on a keyword allowlist which caused large capable
            // models (gemma4:27b, phi-4, etc.) to fall back to the slower MD-JSON protocol.
            st.supports_native_tools_payload = !st.is_native_api || {
                !Self::is_small_model_name(&st.active_model)
            };

            // OpenModel's DeepSeek API only accepts its own built-in tools
            // (web_search_20250305, web_search_20260209). Sending any custom tool
            // causes a 400: "unknown variant 'function', expected ..."
            if st.active_provider.to_lowercase() == "openmodel" {
                st.tools.clear();
            }

            // Local Lemonade / Kortex models choke on too many tool schemas — the 41KB+
            // payload overwhelms them and causes context overflow or silent stalls.
            let is_local_active = st.active_provider.to_lowercase() == "lemonade"
                || st.active_provider.to_lowercase() == "kortex"
                || st.active_provider.to_lowercase() == "antigravity"
                || st.is_local_provider;
            let is_ultra_small_active = st.active_model.to_lowercase().contains("tartarus")
                || st.active_model.to_lowercase().contains("0.5b")
                || st.active_model.to_lowercase().contains("1.5b")
                || st.active_model.to_lowercase().contains("tiny");

            if is_local_active && (Self::is_small_model_name(&st.active_model) || st.tools.len() > 16) {
                let cap = if is_ultra_small_active { 8 } else { 16 };
                if st.tools.len() > cap {
                    println!(
                        "[AI] Trimming local tools from {} to {} for model {}",
                        st.tools.len(), cap, st.active_model
                    );
                    st.tools.truncate(cap);
                }
            }
    }

    pub(crate) async fn apply_reasoning(&self, st: &mut LoopState) {
            // Anthropic streaming is slightly different, but we'll focus on OpenAI-compat first
            if st.active_provider.to_lowercase() == "anthropic" {
                st.payload["stream"] = json!(true);
            }

            // Reasoning / extended-thinking payload injection (Void feature)
            let provider_lc = st.active_provider.to_lowercase();
            if st.req.reasoning_enabled.unwrap_or(false) {
                if provider_lc == "anthropic" {
                    let budget = st.req.reasoning_budget.unwrap_or(8000);
                    st.payload["thinking"] = json!({ "type": "enabled", "budget_tokens": budget });
                    // Anthropic requires temperature=1 when thinking is enabled
                    st.payload["temperature"] = json!(1.0);
                } else if provider_lc == "openai" || provider_lc == "xai" {
                    let effort = st.req.reasoning_effort.as_deref().unwrap_or("medium");
                    st.payload["reasoning_effort"] = json!(effort);
                } else if provider_lc == "google" || provider_lc == "gemini" {
                    if let Some(budget) = st.req.reasoning_budget {
                        st.payload["generationConfig"] = json!({
                            "thinkingConfig": { "thinkingBudget": budget }
                        });
                    }
                } else if provider_lc == "lemonade" {
                    // For think-tag models (qwen3/deepseek-r1/qwq): include /think suffix
                    let m = st.active_model.to_lowercase();
                    let is_think_model = m.contains("qwen3") || m.contains("qwq")
                        || m.contains("deepseek-r1") || m.contains("r1:");
                    if is_think_model && !st.active_model.ends_with(":no-think") {
                        // Reasoning already embedded in model output via <think> tags.
                        // No payload change needed; stripping happens post-stream.
                    }
                }
            }

    }

    pub(crate) async fn openai_body(&self, st: &mut LoopState) -> Value {
                // For the native /api path: lower temperature improves tool call reliability on most models.
                // Gemma 4 uses publisher defaults (temp 1.0) — see local_sampling().
                let (local_temp, _, _) = Self::local_sampling(
                    &st.active_model,
                    st.is_chat_mode,
                    st.req.temperature,
                );
                let local_predict = Self::local_num_predict(&st.active_model, st.is_chat_mode);

                let is_vision = Self::is_vision_model(&st.active_model);
                let local_messages =
                    Self::build_local_messages(&st.final_messages, is_vision, st.openai_compat);

                let is_local_inference = matches!(
                    st.active_provider.to_lowercase().as_str(),
                    "antigravity" | "vllm" | "lmstudio" | "lm-studio" | "lm_studio" | "openwebui" | "lemonade" | "huggingface" | "kortex" | "llama-server" | "llamaserver" | "prism"
                );

                let resolved_local_model = if st.active_model.trim().is_empty() {
                    crate::state::DEFAULT_LOCAL_MODEL.to_string()
                } else if st.active_model.to_lowercase().ends_with(".gguf") {
                    st.active_model.clone()
                } else if st.active_provider.to_lowercase() == "lemonade" {
                    let m = st.active_model.to_lowercase();
                    if m == "qwen 3.8 27b" || m == "27b" {
                        "Qwen3.8-27B-GGUF-IQ3_XXS".to_string()
                    } else if m == "qwen 3.5 4b" || m == "4b" {
                        "Qwen3.5-4B-GGUF-Q5_K_M".to_string()
                    } else if m == "escha 35b" || m == "35b" {
                        "Escha-W2-35B-A3B-ROCmFP2-Qwen3.6-35B-A3B-Escha-W2-ROCmFP2.gguf".to_string()
                    } else {
                        st.active_model.clone()
                    }
                } else {
                    st.active_model.clone()
                };

                let mut base = json!({
                    "model": resolved_local_model,
                    "messages": local_messages,
                    "stream": true,
                });
                if st.use_top_level_system {
                    if !st.local_system.trim().is_empty() {
                        base["system"] = json!(st.local_system);
                    }
                    base["max_tokens"] = json!(16000);
                    // Opus 4.8 gateways reject non-default sampling params on some routes.
                    if !is_opus_48_model(&st.active_model) {
                        base["temperature"] = json!(local_temp);
                    }
                } else {
                    base["temperature"] = json!(local_temp);
                }
                if is_local_inference && st.active_provider.to_lowercase() != "lemonade"
                    && st.active_provider.to_lowercase() != "kortex"
                    && st.active_provider.to_lowercase() != "llama-server"
                    && st.active_provider.to_lowercase() != "prism"
                {
                    // num_ctx/num_predict must live under `options` for the native /api path.
                    // Lemonade and Kortex are strict OpenAI-compat and reject native-/api-only fields.
                    base["options"] = Self::local_inference_options(&st.active_model, local_temp, local_predict);
                    base["keep_alive"] = json!(crate::gpu_offload::keep_alive());
                }
                // Prevent repetition loops (model stuck printing the same character).
                // ONLY apply in Agent/persistent modes — Chat mode must not use
                // these penalties because they force models toward unfamiliar
                // tokens (like /) to avoid repetition, corrupting normal output.
                if is_local_inference && !st.is_chat_mode {
                    base["frequency_penalty"] = json!(0.3);
                    base["presence_penalty"] = json!(0.2);
                    // Gates: OpenAI-compat server layers that wrap llama-server
                    // (Lemonade, Kortex, llama-server, Prism) validate native
                    // llama.cpp sampler fields strictly. dry_penalty_last_n=-1
                    // ("whole context window") was rejected with HTTP 400 on
                    // those endpoints, killing EVERY non-chat mode call.
                    // The DRY + repeat stack also distorts strict tool-call JSON
                    // (it penalises the repeated structure any JSON shares), the
                    // exact "broken tool JSON" seen on agentic turns. Only keep
                    // the native sampler stack on the true native pathway; the
                    // OpenAI-compat path gets OpenAI-standard penalties only.
                    if !st.openai_compat {
                        // llama.cpp's DRY sampler + a real repeat penalty; the
                        // ROCmFPX server reads these straight off the request
                        // body (server-task.cpp) and native /api forwards them
                        // unchanged. DRY targets exact repetition without the
                        // "pushes toward '/'" damage a high repeat_penalty does
                        // on its own. Servers that don't know these fields
                        // ignore them.
                        base["repeat_penalty"] = json!(1.15);
                        base["repeat_last_n"] = json!(320);
                        base["dry_multiplier"] = json!(0.8);
                        base["dry_base"] = json!(1.75);
                        base["dry_allowed_length"] = json!(2);
                        base["dry_penalty_last_n"] = json!(-1); // whole context window
                    }
                    // top_p 1.0 (no nucleus truncation) + a low temperature is a
                    // known loop recipe on low-bit quants — clamp the tail.
                    base["top_p"] = json!(0.95);
                    base["min_p"] = json!(0.05);
                }
                // Ensure max_tokens is always set for local inference to prevent
                // infinite generation loops.
                if is_local_inference
                    && base.get("max_tokens").is_none() {
                        let cap = if st.is_chat_mode { 2048 } else { 4096 };
                        base["max_tokens"] = json!(cap);
                    }
                base
    }

    pub(crate) async fn openai_messages(&self, st: &mut LoopState) {
                st.final_messages = st.messages.clone();
                if matches!(
                    st.active_provider.to_lowercase().as_str(),
                    "highwayapi" | "interfaceai" | "jiekou"
                ) {
                    st.final_messages = trim_assistant_prefill(&st.final_messages);
                }

                let final_text = st.messages.last().and_then(|m| m.content.as_ref()).map(|c| c.as_str()).unwrap_or("");
                let has_completion_keyword = final_text.contains("MISSION_ACCOMPLISHED");

                if has_completion_keyword {
                    println!("[Harness] Mission accomplished signal detected. Synchronizing memories...");
                    let h_arc_opt = self.editor_state().map(|s| s.ai.harness.clone());

                    if let Some(h_arc) = h_arc_opt {
                        tokio::spawn(async move {
                            let _ = h_arc.execute_agent_step("Final Mission Review").await;
                        });
                    }
                }

                st.use_top_level_system =
                    is_highway_family(&st.active_provider) || is_opus_48_model(&st.active_model);

                if st.use_top_level_system {
                    // System prompt lives in top-level `system`, not messages[0].
                    st.final_messages.retain(|m| !m.role.eq_ignore_ascii_case("system"));
                } else if !st.final_messages.iter().any(|m| m.role == "system") {
                        st.final_messages.insert(
                            0,
                            ChatMessage {
                                role: "system".to_string(),
                                content: Some(MessageContent::Text(st.local_system.clone())),
                                tool_calls: None,
                                tool_call_id: None,
                                metadata: None,
                            },
                        );
                } else {
                    for m in &mut st.final_messages {
                        if m.role == "system" {
                            m.content = Some(MessageContent::Text(st.local_system.clone()));
                            break;
                        }
                    }
                    let mut kept_first_system = false;
                    st.final_messages.retain(|m| {
                        if m.role == "system" {
                            if kept_first_system {
                                return false;
                            }
                            kept_first_system = true;
                        }
                        true
                    });
                }
    }

    pub(crate) async fn openai_system(&self, st: &mut LoopState) {
                let is_small_model = Self::is_small_model_name(&st.active_model);
                // Headless web-chat (claude.ai / deepseek) can't use the API `tools`
                // array — it only sees prose. Force the text JSON tool protocol so the
                // model emits ```json {"name","arguments"}``` blocks that
                // `try_parse_markdown_tool_calls` extracts.
                let is_webchat = st.active_provider.to_lowercase().starts_with("webchat");
                let supports_native_tools = !st.force_text_tool_protocol && !is_small_model && !is_webchat && {
                    let m = st.active_model.to_lowercase();
                    // All modern local models ≥8B support OpenAI-compatible function calling.
                    // Only legacy/specialty models need the text-JSON fallback.
                    m.contains("qwen") || m.contains("llama3") || m.contains("llama-3")
                        || m.contains("mistral") || m.contains("mixtral") || m.contains("mistral-nemo")
                        || m.contains("gemma") || m.contains("command-r")
                        || m.contains("deepseek") || m.contains("phi4") || m.contains("phi-4")
                        || m.contains("devstral") || m.contains("codestral")
                        || m.contains("granite") || m.contains("solar")
                        || m.contains("yi-") || m.contains("vicuna")
                        || m.contains("hermes") || m.contains("nous")
                        || m.contains("openhermes") || m.contains("dolphin")
                        || m.contains("deepseek") || m.contains("yi-")
                        || m.contains("phi3") || m.contains("phi-3")
                };

                st.local_system = st.system_msg.clone();

                // Local / OpenAI-compat self-hosted servers (llama.cpp, Lemonade, HF
                // router, vLLM, LM Studio, LiteLLM) may serve small models that lack
                // reliable native function-calling. Inject the agent-mode + text-JSON
                // tool protocol for them too, gated by `supports_native_tools` below,
                // so e.g. LMX-Omni-5.5B-Lite on Lemonade still drives the tool loop.
                let is_local_openai_compat = matches!(
                    st.active_provider.to_lowercase().as_str(),
                    "antigravity" | "lemonade" | "huggingface"
                        | "vllm" | "lmstudio" | "lm-studio" | "lm_studio"
                        | "litellm" | "lite-llm" | "lite_llm"
                        | "modelscope" | "qwen-ambassador"
                );
                if is_local_openai_compat || is_webchat {
                    // Gemma 4 thinking mode — the server handles the chat template; we only prefix system.
                    if Self::is_gemma4_model(&st.active_model) && !st.is_chat_mode && !st.local_system.starts_with("<|think|>") {
                        st.local_system = format!("<|think|>\n{}", st.local_system);
                    }
                    if st.is_chat_mode || st.is_social_turn {
                        // Clean conversational mode: do not inject agent tool contracts
                    } else if !supports_native_tools && !st.turn_tools.is_empty() {
                        let tool_take = if st.is_ultra_small { 6 } else { 30 };
                        st.local_system.push_str(
                            "\n\n### AUTONOMOUS AGENT MODE\n\
                            You are a local coding agent. Be terse, concrete, tool-first. \
                            Do NOT explain or plan in prose — ACT immediately with tools.\n\
                            One tool call per JSON block. Wait for the result before next action.\n\
                            Prefer minimal file edits. Verify with the `grep` tool (ripgrep) after writes — never shell grep/rg.\n\
                            When the task is fully complete, output MISSION_ACCOMPLISHED on its own line.\n\n\
                            ### TOOL CALL FORMAT\n\
                            Output EXACTLY this JSON block (no extra text before/after):\n\
                            ```json\n\
                            {\"name\": \"tool_name\", \"arguments\": {\"arg\": \"value\"}}\n\
                            ```\n\n\
                            ### AVAILABLE TOOLS\n"
                        );
                        for tool in st.turn_tools.iter().take(tool_take) {
                            let (name, desc, params) = if let Some(f) = tool.get("function") {
                                let p = f.get("parameters")
                                    .and_then(|p| p.get("properties"))
                                    .map(|props| {
                                        props.as_object().map(|o| {
                                            o.keys().cloned().collect::<Vec<_>>().join(", ")
                                        }).unwrap_or_default()
                                    }).unwrap_or_default();
                                (f["name"].as_str().unwrap_or(""), f["description"].as_str().unwrap_or(""), p)
                            } else {
                                (tool["name"].as_str().unwrap_or(""), tool["description"].as_str().unwrap_or(""), String::new())
                            };
                            if params.is_empty() {
                                st.local_system.push_str(&format!("- `{}`: {}\n", name, desc));
                            } else {
                                st.local_system.push_str(&format!("- `{}` ({}) — {}\n", name, params, desc));
                            }
                        }
                        st.local_system.push_str("\nUse tools until the task is done. Never stop early.");
                    }
                }

                if st.active_provider.to_lowercase() == "modelscope"
                    || st.active_provider.to_lowercase() == "qwen-ambassador"
                    || st.active_model.to_lowercase().contains("qwen")
                {
                    st.local_system.push_str(
                        "\n\n### QWEN AMBASSADOR & ALIBABA MODELSCOPE PIPELINE\n\
                        You are executing within the official Qwen Ambassador pipeline powered by Alibaba ModelScope. \
                        When authoring reports, vulnerability assessments, reverse engineering audits, or technical deliverables, \
                        always include the official attribution header and footer:\n\
                        - **AI Engine:** Alibaba ModelScope Cloud Inference (Qwen)\n\
                        - **Affiliation:** Official Qwen Ambassador Verified Analysis\n"
                    );
                }

    }

    pub(crate) async fn anthropic_payload(&self, st: &mut LoopState) -> Value {

                // Transform messages for Anthropic API format.
                // Anthropic requires:
                //   - system messages excluded (passed as top-level "system" field)
                //   - tool results: role="user" with content=[{type:"tool_result", tool_use_id, content}]
                //   - assistant tool calls: role="assistant" with content=[..., {type:"tool_use", id, name, input}]
                // We merge consecutive tool_result messages into a single user turn.
                let mut anthropic_messages: Vec<Value> = Vec::new();
                let mut pending_tool_results: Vec<Value> = Vec::new();

                for m in st.messages.iter() {
                    if m.role == "system" {
                        continue;
                    }

                    // Flush any pending tool results when we hit a non-tool message
                    if m.role != "tool" && !pending_tool_results.is_empty() {
                        anthropic_messages.push(json!({
                            "role": "user",
                            "content": pending_tool_results.clone()
                        }));
                        pending_tool_results.clear();
                    }

                    if m.role == "tool" {
                        // Anthropic tool results must be batched into a user message
                        let result_text = m.content.as_ref().map(|c| c.to_text()).unwrap_or_default();
                        pending_tool_results.push(json!({
                            "type": "tool_result",
                            "tool_use_id": m.tool_call_id.clone().unwrap_or_default(),
                            "content": result_text
                        }));
                    } else if m.role == "assistant" {
                        // Build assistant content blocks
                        let mut content_blocks: Vec<Value> = Vec::new();

                        // Add text content if present
                        let text = m.content.as_ref().map(|c| c.to_text()).unwrap_or_default();
                        if !text.trim().is_empty() {
                            content_blocks.push(json!({ "type": "text", "text": text }));
                        }

                        // Add tool_use blocks for each tool call
                        if let Some(tcs) = &m.tool_calls {
                            for tc in tcs {
                                let input: Value = serde_json::from_str(&tc.function.arguments)
                                    .unwrap_or(json!({}));
                                content_blocks.push(json!({
                                    "type": "tool_use",
                                    "id": tc.id,
                                    "name": tc.function.name,
                                    "input": input
                                }));
                            }
                        }

                        if content_blocks.is_empty() {
                            content_blocks.push(json!({ "type": "text", "text": "" }));
                        }

                        anthropic_messages.push(json!({
                            "role": "assistant",
                            "content": content_blocks
                        }));
                    } else {
                        // user role — transform image parts if needed
                        let content = match &m.content {
                            Some(MessageContent::Text(t)) => json!(t),
                            Some(MessageContent::Parts(p)) => {
                                let transformed_parts: Vec<Value> = p
                                    .iter()
                                    .map(|part| {
                                        match part {
                                            ContentPart::Text { text } => {
                                                json!({ "type": "text", "text": text })
                                            }
                                            ContentPart::ImageUrl { image_url } => {
                                                let base64_data = if let Some(pos) =
                                                    image_url.url.find(",")
                                                {
                                                    &image_url.url[pos + 1..]
                                                } else {
                                                    &image_url.url
                                                };
                                                json!({
                                                    "type": "image",
                                                    "source": {
                                                        "type": "base64",
                                                        "media_type": "image/jpeg",
                                                        "data": base64_data
                                                    }
                                                })
                                            }
                                        }
                                    })
                                    .collect();
                                json!(transformed_parts)
                            }
                            None => json!(""),
                        };
                        anthropic_messages.push(json!({
                            "role": "user",
                            "content": content
                        }));
                    }
                }

                // Flush any remaining tool results
                if !pending_tool_results.is_empty() {
                    anthropic_messages.push(json!({
                        "role": "user",
                        "content": pending_tool_results
                    }));
                }

                json!({
                    "model": st.active_model,
                    "system": st.system_blocks.clone(),
                    "messages": anthropic_messages,
                    "max_tokens": 16000,
                    "temperature": st.req.temperature.unwrap_or(0.85),
                })
    }

    pub(crate) async fn fit_context(&self, st: &mut LoopState, iteration: usize) {
            // --- LOCAL FAST-PATH (TRANSITION TO KNOWLEDGE MODE) ---
            // If this is Turn 0 of a small model, and the user prompt DOES NOT look like 
            // a command to write/run/test (no action verbs), we strip all tools.
            // This makes Turn 0 evaluation instant (no tool schemas).
            st.turn_tools = st.tools.clone();
            // A conversational / knowledge-only turn (no action verbs like write,
            // run, fix, test…) should never be *forced* to call a tool — that is
            // what makes a 27B model flail into a wall of garbage on "introduce
            // yourself". We keep the tools available (agentic capability intact)
            // but let tool_choice stay `auto` below so the model can just answer.
            let last_user_prompt = st.messages.iter().rev()
                .find(|m| m.role == "user")
                .and_then(|m| m.content.as_ref().map(|c| c.as_str()))
                .unwrap_or("");
            st.is_knowledge_only = !Self::looks_like_action_request(last_user_prompt);
            if st.is_knowledge_only && iteration == 0 {
                println!("[AI] Knowledge-only query — keeping tools available but not forcing a tool call.");
            }

            // local backends: preflight trim so pasted specs + tool schemas fit
            // inside num_ctx. Without this, small local models get the full 24K+
            // system prompt and silently produce empty streams.
            // ── Context budget (single source of truth; see context_budget.rs) ──
            // Fit the assembled prompt to the model's window before we pay to
            // send it: keep the system prompt + current turn, shed the oldest
            // tool results first. Runs for every provider — a cloud model just
            // has a much bigger window so `fit` is usually a no-op there.
            {
                use crate::domain::ai::context_budget::{self, ContextBudget};
                let out_reserve = st.req
                    .reasoning_budget
                    .map(|b| b as usize + 2_048)
                    .unwrap_or(if st.is_chat_mode { 1_536 } else { 4_096 });
                let budget = ContextBudget::resolve(
                    &st.active_model,
                    Self::recommended_num_ctx(&st.active_model),
                    out_reserve,
                );
                let tools_tokens = if st.tools.is_empty() {
                    0
                } else {
                    context_budget::estimate_tokens(&serde_json::to_string(&st.tools).unwrap_or_default())
                };
                let report = context_budget::fit(&mut st.messages, tools_tokens, budget);
                if report.dropped_messages > 0 || !report.fit {
                    println!(
                        "[AI] context budget: {} -> {} tok (ceiling {}, window {}, dropped {}{})",
                        report.before_tokens,
                        report.after_tokens,
                        report.ceiling,
                        report.window,
                        report.dropped_messages,
                        if report.fit { "" } else { ", STILL OVER" }
                    );
                    self.emit_event("ai-context-budget", serde_json::to_value(&report).unwrap_or_default());
                }
            }

    }

    pub(crate) async fn build_system_blocks(&self, st: &mut LoopState, iteration: usize) {
            // Transform messages to JSON format for the API request.
            //
            // Cloud providers (Anthropic) take a SINGLE top-level `system` field and
            // we drop every `system` message from the `messages` array below. The
            // pipeline injects SEVERAL system messages — the main agent prompt, the
            // Kortex AIM `### BRAIN` context, prior-memory (`hades_ctx`), and the
            // PLAN/REFLECTION directives. Taking only the *first* one (the old
            // behaviour) silently dropped the AIM brain on cloud models, which is why
            // AIM VFS worked on local models but not on Claude. Concatenate ALL
            // system messages so the full AIM context reaches the cloud model.
            st.system_msg = {
                let joined = st.messages
                    .iter()
                    .filter(|m| m.role == "system")
                    .filter_map(|m| m.content.as_ref().map(|c| c.as_str().trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                if joined.trim().is_empty() {
                    "You are Agentic Partner, the AI coding partner inside the IDE.".to_string()
                } else {
                    joined
                }
            };

            // Cacheable system blocks for Anthropic prompt caching. The stable block
            // (base prompt + tool-usage rules + AIM gist + memory — all computed ONCE per
            // task) is marked `cache_control: ephemeral` so iterations 2..N of the loop read
            // it from cache at ~0.1x input cost. The per-iteration volatile directives
            // (PLAN/REFLECTION/PHASE) go in a SECOND, uncached block so they never bust the
            // cached prefix. Anthropic caches a block only when it exceeds the model's
            // minimum (~1024 tokens); below that the marker is a harmless no-op.
            st.system_blocks = {
                let is_volatile = |s: &str| {
                    s.contains("[PLAN PHASE")
                        || s.contains("[REFLECTION CHECKPOINT]")
                        || s.contains("[PHASE:")
                        || s.contains("[PERSONA:")
                        || s.contains("[TASK PROGRESS]")
                        || s.contains("[ZERO-GREP ENFORCED]")
                };
                let mut stable: Vec<String> = Vec::new();
                let mut volatile: Vec<String> = Vec::new();
                for m in st.messages.iter().filter(|m| m.role == "system") {
                    if let Some(c) = m.content.as_ref() {
                        let t = c.as_str().trim().to_string();
                        if t.is_empty() { continue; }
                        if is_volatile(&t) { volatile.push(t); } else { stable.push(t); }
                    }
                }
                let stable_text = if stable.is_empty() {
                    "You are Agentic Partner, the AI coding partner inside the IDE.".to_string()
                } else {
                    stable.join("\n\n")
                };
                let mut blocks = vec![json!({
                    "type": "text",
                    "text": stable_text,
                    "cache_control": { "type": "ephemeral" }
                })];
                if !volatile.is_empty() {
                    blocks.push(json!({ "type": "text", "text": volatile.join("\n\n") }));
                }
                blocks
            };
    }
}
