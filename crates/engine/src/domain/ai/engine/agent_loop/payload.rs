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
                    Self::inject_anthropic_tools(st);
                } else {
                    Self::inject_openai_tools(st);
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

    /// Anthropic / OpenModel tool schema: `{ name, description, input_schema }`.
    fn inject_anthropic_tools(st: &mut LoopState) {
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
    }

    /// OpenAI-style tool schema plus `tool_choice`.
    fn inject_openai_tools(st: &mut LoopState) {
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
