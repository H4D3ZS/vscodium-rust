//! The autonomous agent loop (tool-use orchestration).
use anyhow::{anyhow, Result};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use super::agent_loop::slash::SlashResult;
use super::agent_loop::PromptParts;
use super::agent_loop::{early, COLD_START_SECS, step, ToolRun, MAX_REFUSAL_REFRAMES};
pub use super::guards::*;
pub use super::subagent::*;
pub(crate) use super::domain_tools::*;
use super::types::*;
use super::sentient::{Sentient, LOCAL_ESSENTIAL_TOOLS};
use super::streaming::push_chat_stream;
use crate::domain::safe_io::drain_front_to_cap;


/// Bounds concurrent fire-and-forget auto-learn tasks: an agent writing a
/// burst of files must not spawn one unbounded task per write.
pub(crate) static AUTO_LEARN_PERMITS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);






impl Sentient {
    /// Final anti-hallucination pass on an agent-loop answer: ground file/symbol
    /// references against the real workspace and, when configured, qualify or
    /// withhold a low-confidence ungrounded claim. Mirrors the single-shot path
    /// (`streaming.rs` `single_shot_completion`), which was previously the ONLY
    /// place `reliability::finalize` ran — the agent loop's own final answers
    /// bypassed it entirely. Defaults ON for local models, off for cloud (either
    /// forced via `KORTEX_GROUNDING` / `KORTEX_ABSTAIN`); a no-op when both are off.
    pub(crate) fn ground_final_answer(&self, text: String, is_local: bool) -> String {
        crate::domain::ai::reliability::finalize(
            &text,
            &self.ai_tools.get_root_path(),
            None,
            false,
            is_local,
        )
    }

    pub async fn autonomous_loop(
        self: Arc<Self>,
        req: AiRequest,
        on_chunk: Option<Arc<dyn Fn(&str) + Send + Sync>>
    ) -> Result<String> {
        let mut st = super::agent_loop::LoopState::new(req, on_chunk);
        st.request_id = uuid::Uuid::new_v4()
            .to_string()
            .chars()
            .take(8)
            .collect::<String>();
        // Lemonade omni collections (e.g. LMX-Omni-5.5B-Lite) must be resolved to
        // their LLM component before chatting — sending the collection name force-
        // loads whisper/TTS/image and fails. Mirrors the official Lemonade app.
        if st.req.provider.to_lowercase() == "lemonade" {
            let resolved = self.resolve_lemonade_chat_model(&st.req).await;
            if resolved != st.req.model {
                println!(
                    "[{}] Lemonade collection '{}' → LLM component '{}'",
                    st.request_id, st.req.model, resolved
                );
                st.req.model = resolved;
            }
        }
        println!(
            "[{}] AI Loop starting for provider: {}, model: {}",
            st.request_id, st.req.provider, st.req.model
        );
        // Always refresh file/memory caches at the start of each request so
        // the AI sees the current state of the workspace, not a stale snapshot.
        {
            let mut c = self.project_files_cache.lock().await; *c = None;
            let mut c = self.workspace_memory_cache.lock().await; *c = None;
            let mut c = self.global_brain_cache.lock().await; *c = None;
        }
        
        // --- COMPLETION MODE BYPASS (Low-Latency FIM) ---
        if st.req.mode.as_deref() == Some("Completion") {
            println!("[AI] Completion mode bypass activated for {}", st.req.model);
            return self.single_shot_completion(st.req).await;
        }

        self.classify_request(&mut st).await;
        self.offload_preflight(&mut st).await;
        self.connectivity_preflight(&mut st).await?;
        self.project_listing(&mut st).await;
        self.memory_files(&mut st).await;
        self.brain_memory(&mut st).await;
        self.knowledge_briefs(&mut st).await;
        self.aim_prune(&mut st).await;
        self.aim_map(&mut st).await;
        self.recall_context(&mut st).await;
        // IMPORTANT: project_memory is NOT arbitrarily truncated here.
        // The Kortex gist (build_compact_gist) is already ~100 tokens.
        // Raw file dumps above are capped per-source to prevent prompt-eval lag.
        // All together this should stay well under 4K tokens for local models.
        self.explore_context(&mut st).await;
        self.init_counters(&mut st).await;
        early!(self.merge_history(&mut st).await?);
        self.load_tools(&mut st).await;
        self.trim_tools(&mut st).await;
        // 4. System Prompt Logic
        let has_custom_system = st.messages.iter().any(|m| m.role == "system");
        if !has_custom_system {
            let mut pp = PromptParts::default();
            self.prompt_template(&mut st, &mut pp).await;

            self.prompt_inputs(&mut st, &mut pp).await;

            self.mode_sections(&mut st, &mut pp).await;
            self.select_prompt(&mut st, &mut pp).await;

            self.refine_prompt(&mut st, &mut pp).await;
            self.repo_map_prompt(&mut st, &mut pp).await;
            self.finalize_prompt(&mut st, &mut pp).await;
        }

        self.init_run_state(&mut st).await;
        self.detect_intent(&mut st).await;
        self.plan_run(&mut st).await;
        // ── Refusal recovery state ───────────────────────────────────────────
        // On a moralizing decline of an authorized action, reframe the
        // authorization and retry on the SAME model (bounded). We never switch
        // the user's chosen model.
        st.refusal_reframes = 0;

        // Loop for up to max_iterations of message generation and tool execution
        // Initialize memory budget with circuit breaker
        let budget = crate::domain::ai::memory_budget::MemoryBudget::new(
            crate::domain::ai::memory_budget::BudgetConfig::default()
        );

        for iteration in 0..st.max_iterations {
            // Memory budget check with circuit breaker
            budget.update_rss();
            budget.reset_iteration();
            if !budget.should_continue() {
                let state = budget.state();
                let rss_mb = budget.current_rss() / (1024 * 1024);
                println!("[AI] Circuit breaker tripped ({:?}) at iteration {iteration}, RSS={rss_mb}MB — stopping.", state);
                self.emit_event("ai-error", json!({
                    "error": format!("Memory budget exceeded (RSS: {rss_mb}MB, state: {:?}). Stopping to prevent crash.", state)
                }));
                break;
            }

            self.prepare_messages(&mut st, iteration).await;
            self.tool_nudges(&mut st, iteration).await;
            self.fable_prompts(&mut st, iteration).await;
            self.reflection_checkpoint(&mut st, iteration).await;
            step!(self.begin_step(&mut st, iteration).await?);
            self.phase_wrap(&mut st, iteration).await;

            step!(self.select_route(&mut st, iteration).await?);
            self.fit_tool_results(&mut st).await;
            self.detect_compat(&mut st).await;
            self.inject_plan_directive(&mut st, iteration).await;
            self.phase_telemetry(&mut st, iteration).await;

            self.build_system_blocks(&mut st, iteration).await;
            self.fit_context(&mut st, iteration).await;
            st.payload = if st.active_provider.to_lowercase() == "anthropic" {
                self.anthropic_payload(&mut st).await
            } else {
                self.openai_system(&mut st).await;
                self.openai_messages(&mut st).await;
                self.openai_body(&mut st).await
            };

            self.apply_reasoning(&mut st).await;
            self.adapt_local_tools(&mut st).await;

            self.inject_tools(&mut st).await?;

            self.force_tool_choice(&mut st).await;

            self.resolve_target(&mut st).await?;
            let request = self.build_request(&mut st).await;

            self.log_payload(&mut st).await;

            step!(self.send_request(&mut st, &request, iteration).await?);

            step!(self.check_status(&mut st, &request).await?);

            st.full_content = String::new();
            // Thinking models (e.g. Qwen3.5-MTP via Lemonade) may stream the whole
            // turn into `reasoning_content` and leave `content` empty. Buffer it so we
            // can promote it to the answer if no real content/tool-call ever arrives.
            st.reasoning_buf = String::new();
            st.native_tool_calls = Vec::new(); // Accumulate native tool calls
            st.stream.sse_lines_seen = 0usize; // SSE lines that actually arrived (stall + empty-stream detection)
            // Anthropic streaming: track in-progress tool_use blocks by index
            st.stream.anthropic_tool_builders = std::collections::HashMap::new(); // index -> (id, name, partial_json)

            // Check if the response is actually an error disguised as HTTP 200.
            step!(self.check_json_error(&mut st).await?);

            step!(self.read_stream(&mut st, iteration).await?);
            step!(self.validate_stream(&mut st).await?);
            self.promote_reasoning(&mut st).await;
            self.emit_final_progress(&mut st).await;
            self.clean_thinking(&mut st).await;
            self.record_assistant(&mut st).await;
            self.parse_fallback_tools(&mut st).await;
            // Process tool calls if present
            if st.chat_message.tool_calls.is_some() {
                step!(self.run_tool_calls(&mut st, iteration).await?);
            } else {
                // No tool calls, AI just answered.
                step!(self.text_turn(&mut st, iteration).await?);
            }
        } // end of iteration loop

        // Gracefully return the last assistant message if we hit the iteration ceiling
        let last_content = {
            let state = self.conversation_state.lock().await;
            state.iter().rev()
                .find(|m| m.role == "assistant" && m.content.as_ref().map(|c| !c.to_text().trim().is_empty()).unwrap_or(false))
                .and_then(|m| m.content.as_ref())
                .map(|c| c.to_text())
                .unwrap_or_default()
        };
        println!("[AI] Max iterations ({}) reached. Returning last response.", st.max_iterations);
        // Prefer the best captured answer (incl. promoted reasoning) over an empty
        // or placeholder turn so a thinking model never ends with "(no response)".
        let return_res = if !last_content.trim().is_empty() {
            last_content
        } else if !st.best_response.trim().is_empty() {
            st.best_response
        } else {
            "Iteration limit reached. Mission may be incomplete.".to_string()
        };

        if !return_res.trim().is_empty() {
            let assistant_msg = ChatMessage {
                role: "assistant".to_string(),
                content: Some(MessageContent::Text(return_res.clone())),
                tool_calls: None,
                tool_call_id: None,
                metadata: None,
            };
            self.memory_store.store_message(&assistant_msg).await;
        }
        self.memory_store.flush_to_disk().await;
        Ok(self.ground_final_answer(return_res, st.is_local_provider))
    }

}


