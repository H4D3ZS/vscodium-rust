//! Aggregate phases: each runs a fixed sequence of the step functions in the
//! sibling modules, so `autonomous_loop` reads as the list of phases.
use super::{sub, Flow, LoopState, PromptParts};
use crate::domain::ai::engine::sentient::Sentient;
use crate::domain::ai::engine::types::*;
use anyhow::Result;
use serde_json::json;

const ASK_INSTRUCTIONS: &str = concat!(
    "Answer the latest question in plain language or Markdown. ",
    "Use the supplied conversation and source excerpts as evidence. Say what is unknown. ",
    "Cite source paths and line numbers when provided. ",
    "You have no tools in Ask mode. Do not emit tool-call markup or claim to have edited, run, or checked anything.",
);

fn is_tool_protocol(text: &str) -> bool {
    let text = text.trim_start();
    text.starts_with("<tool_call>") || text.starts_with("<function=")
}

impl Sentient {
    /// Run id, Lemonade model resolution, cache reset and the completion bypass.
    pub(crate) async fn begin_run(&self, st: &mut LoopState) -> Result<Flow> {
        if st.req.mode.as_deref() != Some("Subagent") {
            self.reset_stop_signal();
        }
        if st.req.mode.as_deref() == Some(SOURCE_REVIEW_MODE) {
            return tokio::select! {
                biased;
                stopped = self.wait_for_stop() => Ok(Flow::Done(stopped)),
                review = self.source_review(&st.req) => review.map(Flow::Done),
            };
        }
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
        st.mode_str = st.req.mode.as_deref().unwrap_or("Agent").to_owned();
        st.is_chat_mode = matches!(st.mode_str.as_str(), "Ask" | "Chat");
        println!(
            "[{}] AI Loop starting for provider: {}, model: {}, mode: {}",
            st.request_id, st.req.provider, st.req.model, st.mode_str
        );
        // Always refresh file/memory caches at the start of each request so
        // the AI sees the current state of the workspace, not a stale snapshot.
        {
            let mut c = self.project_files_cache.lock().await;
            *c = None;
            let mut c = self.workspace_memory_cache.lock().await;
            *c = None;
            let mut c = self.global_brain_cache.lock().await;
            *c = None;
        }

        // --- COMPLETION MODE BYPASS (Low-Latency FIM) ---
        if st.req.mode.as_deref() == Some("Completion") {
            println!("[AI] Completion mode bypass activated for {}", st.req.model);
            let req = std::mem::take(&mut st.req);
            return Ok(Flow::Done(self.single_shot_completion(req).await?));
        }
        Ok(Flow::Next)
    }

    /// Everything before the first model call: context, tools, system prompt, flags.
    pub(crate) async fn prepare_run(&self, st: &mut LoopState) -> Result<Flow> {
        self.classify_request(st).await;
        self.offload_preflight(st).await;
        self.connectivity_preflight(st).await?;
        self.init_counters(st).await;
        if st.is_chat_mode {
            self.prepare_ask(st).await;
            return Ok(Flow::Next);
        }
        self.project_listing(st).await;
        self.memory_files(st).await;
        self.brain_memory(st).await;
        self.knowledge_briefs(st).await;
        self.aim_prune(st).await;
        self.aim_map(st).await;
        self.recall_context(st).await;
        // IMPORTANT: project_memory is NOT arbitrarily truncated here.
        // The Kortex gist (build_compact_gist) is already ~100 tokens.
        self.explore_context(st).await;
        sub!(self.merge_history(st).await?);
        self.load_tools(st).await;
        self.trim_tools(st).await;
        crate::domain::ai::mcp_names::qualify_tool_list(&mut st.tools);
        // 4. System Prompt Logic
        let has_custom_system = st.messages.iter().any(|m| m.role == "system");
        if !has_custom_system {
            let mut pp = PromptParts::default();
            self.prompt_template(st, &mut pp).await;

            self.prompt_inputs(st, &mut pp).await;

            self.mode_sections(st, &mut pp).await;
            self.select_prompt(st, &mut pp).await;

            self.refine_prompt(st, &mut pp).await;
            self.repo_map_prompt(st, &mut pp).await;
            self.finalize_prompt(st, &mut pp).await;
        }

        self.init_run_state(st).await;
        self.detect_intent(st).await;
        self.plan_run(st).await;
        // ── Refusal recovery state ───────────────────────────────────────────
        // On a moralizing decline of an authorized action, reframe the
        st.refusal_reframes = 0;
        Ok(Flow::Next)
    }

    async fn prepare_ask(&self, st: &mut LoopState) {
        // The client supplies the selected conversation. Workspace agent memory
        // may contain plans, prior tool results, and turns from other chats.
        st.messages.push(ChatMessage {
            role: "system".into(),
            content: Some(MessageContent::Text(ASK_INSTRUCTIONS.into())),
            ..Default::default()
        });
        st.messages.extend(st.req.messages.iter().filter_map(|message| {
            if message.role == "tool"
                || (message.role == "assistant"
                    && message.content.as_ref().is_none_or(|text| {
                        text.as_str().trim().is_empty() || is_tool_protocol(text.as_str())
                    }))
            {
                return None;
            }
            let mut text_message = message.clone();
            text_message.tool_calls = None;
            text_message.tool_call_id = None;
            Some(text_message)
        }));
        self.trim_tools(st).await;
        self.plan_run(st).await;
    }

    async fn attach_ask_note_evidence(&self, st: &mut LoopState) {
        if !st.is_chat_mode || !st.active_provider.eq_ignore_ascii_case("kortex") {
            return;
        }
        let endpoint = self.get_endpoint(&st.active_provider, &st.req);
        let is_local = url::Url::parse(&endpoint).is_ok_and(|endpoint| match endpoint.host() {
            Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        });
        if !is_local {
            return;
        }
        let Some(MessageContent::Text(question)) = st.messages.iter_mut().rev()
            .find(|message| message.role == "user")
            .and_then(|message| message.content.as_mut())
        else {
            return;
        };
        if !question.contains("[[") {
            return;
        }
        let query = question[..question.floor_char_boundary(16_384)].to_owned();
        let root = self.ai_tools.get_root_path_async().await;
        let evidence = tokio::task::spawn_blocking(move || {
            crate::domain::knowledge::workspace_notes::evidence_for_question(&root, &query)
        }).await;
        if let Ok(Some(evidence)) = evidence {
            question.push_str("\n\n");
            question.push_str(&crate::domain::ai::provenance::wrap_reference(
                &evidence, "the workspace note graph",
            ));
        }
    }

    /// Memory circuit breaker; `false` stops the loop.
    pub(crate) fn within_budget(
        &self,
        budget: &crate::domain::ai::memory_budget::MemoryBudget,
        iteration: usize,
    ) -> bool {
        budget.update_rss();
        budget.reset_iteration();
        if budget.should_continue() {
            return true;
        }
        let state = budget.state();
        let rss_mb = budget.current_rss() / (1024 * 1024);
        println!("[AI] Circuit breaker tripped ({:?}) at iteration {iteration}, RSS={rss_mb}MB — stopping.", state);
        self.emit_event("ai-error", json!({
            "error": format!("Memory budget exceeded (RSS: {rss_mb}MB, state: {:?}). Stopping to prevent crash.", state)
        }));
        false
    }

    /// Token / cost / wall-clock ceiling of the run: the stop message once one is
    /// hit. Auto mode does not lift these.
    pub(crate) fn budget_stop(&self, st: &LoopState) -> Option<String> {
        let why = st.budget.exceeded()?;
        println!("[AI] Run budget exceeded: {why} - stopping.");
        self.emit_event(
            "ai-error",
            json!({ "error": format!("Run stopped: {why} exceeded") }),
        );
        Some(format!(
            "Run stopped: the {why} was exceeded. Raise it with KORTEX_RUN_MAX_TOKENS / \
             KORTEX_RUN_MAX_COST_USD / KORTEX_RUN_MAX_SECS if this run is meant to be that large."
        ))
    }

    /// Per-iteration context hygiene, directives and provider/model routing.
    pub(crate) async fn prepare_turn(&self, st: &mut LoopState, iteration: usize) -> Result<Flow> {
        self.prepare_messages(st, iteration).await;
        self.tool_nudges(st, iteration).await;
        self.fable_prompts(st, iteration).await;
        self.reflection_checkpoint(st, iteration).await;
        sub!(self.begin_step(st, iteration).await?);
        self.phase_wrap(st, iteration).await;
        sub!(self.select_route(st, iteration).await?);
        self.attach_ask_note_evidence(st).await;
        self.fit_tool_results(st).await;
        self.detect_compat(st).await;
        self.inject_plan_directive(st, iteration).await;
        self.phase_telemetry(st, iteration).await;
        Ok(Flow::Next)
    }

    /// Builds the provider payload and the HTTP request for this turn.
    pub(crate) async fn build_turn_request(
        &self,
        st: &mut LoopState,
        iteration: usize,
    ) -> Result<reqwest::RequestBuilder> {
        self.fit_context(st, iteration).await;
        self.build_system_blocks(st, iteration).await;
        st.payload = if st.active_provider.to_lowercase() == "anthropic" {
            self.anthropic_payload(st).await
        } else {
            self.openai_system(st).await;
            self.openai_messages(st).await;
            self.openai_body(st).await
        };
        self.apply_reasoning(st).await;
        self.adapt_local_tools(st).await;
        self.inject_tools(st).await?;
        self.force_tool_choice(st).await;
        self.resolve_target(st).await?;
        let request = self.build_request(st).await;
        self.log_payload(st).await;
        Ok(request)
    }

    /// Sends the request and streams the answer into the turn buffers.
    pub(crate) async fn call_model(
        &self,
        st: &mut LoopState,
        request: &reqwest::RequestBuilder,
        iteration: usize,
    ) -> Result<Flow> {
        tokio::select! {
            biased;
            stopped = self.wait_for_stop() => Ok(Flow::Done(stopped)),
            result = async {
                sub!(self.send_request(st, request, iteration).await?);
                sub!(self.check_status(st, request).await?);
                st.full_content.clear();
                st.reasoning_buf.clear();
                st.native_tool_calls.clear();
                st.stream.sse_lines_seen = 0;
                st.stream.anthropic_tool_builders.clear();
                sub!(self.check_json_error(st).await?);
                sub!(self.read_stream(st, iteration).await?);
                Ok(Flow::Next)
            } => result,
        }
    }

    /// Turns the streamed text into an assistant message with tool calls.
    pub(crate) async fn interpret_response(&self, st: &mut LoopState) -> Result<Flow> {
        if st.is_chat_mode {
            st.native_tool_calls.clear();
        }
        sub!(self.validate_stream(st).await?);
        self.promote_reasoning(st).await;
        self.emit_final_progress(st).await;
        self.clean_thinking(st).await;
        if st.is_chat_mode && is_tool_protocol(&st.full_content) {
            return Err(anyhow::anyhow!("The model returned a tool call instead of a text answer in Ask mode."));
        }
        self.record_assistant(st).await;
        self.parse_fallback_tools(st).await;
        Ok(Flow::Next)
    }

    /// Reached when the loop ends without a final answer (budget or ceiling).
    pub(crate) async fn finish_without_answer(&self, st: &mut LoopState) -> Result<String> {
        // Gracefully return the last assistant message if we hit the iteration ceiling
        let last_content = {
            let state = self.conversation_state.lock().await;
            state
                .iter()
                .rev()
                .find(|m| {
                    m.role == "assistant"
                        && m.content
                            .as_ref()
                            .map(|c| !c.to_text().trim().is_empty())
                            .unwrap_or(false)
                })
                .and_then(|m| m.content.as_ref())
                .map(|c| c.to_text())
                .unwrap_or_default()
        };
        println!(
            "[AI] Max iterations ({}) reached. Returning last response.",
            st.max_iterations
        );
        // Prefer the best captured answer (incl. promoted reasoning) over an empty
        // or placeholder turn so a thinking model never ends with "(no response)".
        let return_res = if !last_content.trim().is_empty() {
            last_content
        } else if !st.best_response.trim().is_empty() {
            std::mem::take(&mut st.best_response)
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
        Ok(self.ground_final_answer(return_res, st.is_local_provider))
    }
}
