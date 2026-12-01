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
                Self::tune_local_base(st, &mut base, is_local_inference, local_temp, local_predict);
                base
    }

    /// Sampling / repetition / token-cap tuning for local inference servers.
    fn tune_local_base(st: &LoopState, base: &mut Value, is_local_inference: bool, local_temp: f32, local_predict: u32) {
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
}
