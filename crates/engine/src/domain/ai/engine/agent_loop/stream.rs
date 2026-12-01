use super::{COLD_START_SECS, Flow, LoopState, WARM_TOKEN_SECS, lstep, sub};
use futures::StreamExt;
use crate::domain::ai::engine::guards::*;
use crate::domain::ai::engine::sentient::Sentient;
use anyhow::{Result, anyhow};
use serde_json::{Value, json};
use crate::domain::ai::engine::types::*;


impl Sentient {
    pub(crate) async fn ingest_lines(&self, st: &mut LoopState, iteration: usize) -> Result<Flow> {
                while let Some(pos) = st.stream.line_buffer.find('\n') {
                    if let Some(msg) = self.stopped_message() {
                        println!("[AI] Stream line parse interrupted by stop signal");
                        return Ok(Flow::Done(msg));
                    }
                    let line = st.stream.line_buffer[..pos].trim().to_string();
                    st.stream.line_buffer = st.stream.line_buffer[pos + 1..].to_string();
                    st.stream.sse_lines_seen += 1;

                    if line.is_empty() || line == "data: [DONE]" {
                        continue;
                    }

                    let json_str = if line.starts_with("data: ") {
                        &line[6..]
                    } else {
                        &line
                    };

                    if let Ok(val) = serde_json::from_str::<Value>(json_str) {
                        let mut delta_to_emit = None;

                        self.parse_openai_delta(st, &val, &mut delta_to_emit).await;
                        self.emit_stream_progress(st, &val, &mut delta_to_emit).await;
                        self.parse_native_chat(st, &val, &mut delta_to_emit).await;
                        self.log_anthropic_usage(&val);
                        self.parse_stream_tool_calls(st, &val, &mut delta_to_emit, iteration).await;
                        self.parse_anthropic_blocks(st, &val, &mut delta_to_emit).await;
                        if let Some(delta) = delta_to_emit {
                            if !delta.is_empty() && st.on_chunk.is_none() {
                                self.emit_event("ai-content-delta", json!({ "delta": delta }));
                            }
                        }

                        // Extract thoughts/reasoning if available (Gemini/OpenAI o1/etc.)
                        if let Some(thought) = val["choices"][0]["delta"]["thought"].as_str() {
                            self.emit_event("ai-thinking", json!({ "thought": thought }));
                        } else if let Some(thought) = val["message"]["thought"].as_str() {
                            self.emit_event("ai-thinking", json!({ "thought": thought }));
                        }
                    } else {
                        // If not JSON and not empty, it might be a raw chunk (some providers do this)
                        // But mostly we expect JSON lines here.
                    }
                }
        Ok(Flow::Next)
    }

    pub(crate) async fn stall_check(&self, st: &mut LoopState) -> Result<Flow> {
        let now = std::time::Instant::now();
                if now >= st.stream.token_deadline {
                    // No new tokens within the budget. Only flag a stall (→ salvage +
                    // recovery) if transport data actually arrived; a totally silent
                    // cold start with zero lines is handled by the empty-stream path.
                    if st.stream.sse_lines_seen > 0 {
                        st.stream_stalled = true;
                        println!(
                            "[{}] STREAM STALL: no new tokens for {}s after {} lines (model: {}, provider: {}) — salvaging partial turn.{}",
                            st.request_id, WARM_TOKEN_SECS, st.stream.sse_lines_seen, st.active_model, st.active_provider,
                            st.offload_stall_hint.as_deref()
                                .map(|h| format!(" Likely cause: {}", h))
                                .unwrap_or_default()
                        );
                    }
                    return Ok(Flow::Break);
                }
        Ok(Flow::Next)
    }

    pub(crate) async fn degenerate_check(&self, st: &mut LoopState) -> Result<Flow> {
                // Catch a degenerate stream before it burns the whole
                // max_tokens budget: a verbatim repetition lock, OR a collapse
                let combined_len = st.full_content.len() + st.reasoning_buf.len();
                if combined_len >= 400 && combined_len - st.stream.last_loop_scan_len >= 600 {
                    st.stream.last_loop_scan_len = combined_len;
                    let buf_name = if st.reasoning_buf.len() >= st.full_content.len() {
                        "reasoning"
                    } else {
                        "content"
                    };
                    let buf = if buf_name == "reasoning" { &st.reasoning_buf } else { &st.full_content };
                    let hit = degenerate_loop_start(buf)
                        .map(|cut| ("cycling", cut))
                        .or_else(|| symbol_collapse_start(buf).map(|cut| ("collapsed to line-noise", cut)));
                    if let Some((why, cut)) = hit {
                        let before = buf.len();
                        if buf_name == "reasoning" {
                            st.reasoning_buf.truncate(cut);
                        } else {
                            st.full_content.truncate(cut);
                        }
                        println!(
                            "[{}] DEGENERATE STREAM: {} buffer {} — cut {} bytes ({}→{}), salvaging turn.",
                            st.request_id, buf_name, why, before - cut, before, cut
                        );
                        self.emit_event("ai-repetition-loop", json!({
                            "buffer": buf_name,
                            "reason": why,
                            "dropped_bytes": before - cut,
                            "model": st.active_model,
                            "provider": st.active_provider,
                        }));
                        st.stream_stalled = true;
                        return Ok(Flow::Break);
                    }
                }
        Ok(Flow::Next)
    }

    pub(crate) async fn track_activity(&self, st: &mut LoopState) {
                let activity: usize = st.stream.tokens_count
                    + st.full_content.len()
                    + st.reasoning_buf.len()
                    + st.native_tool_calls
                        .iter()
                        .map(|t| t.id.len() + t.function.name.len() + t.function.arguments.len())
                        .sum::<usize>()
                    + st.stream.anthropic_tool_builders.values().map(|b| b.2.len()).sum::<usize>();
                if activity > st.stream.max_activity {
                    st.stream.max_activity = activity;
                    // A real token landed — reset to the tight warm budget.
                    st.stream.token_deadline = std::time::Instant::now()
                        + std::time::Duration::from_secs(WARM_TOKEN_SECS);
                }
    }

    pub(crate) async fn validate_stream(&self, st: &mut LoopState) -> Result<Flow> {
            if let Some(msg) = self.stopped_message() {
                println!("[AI] Post-stream stop before processing response");
                return Ok(Flow::Done(msg));
            }

            println!(
                "AI Stream finished. Total content length: {}",
                st.full_content.len()
            );

            // Empty-stream detection: if the provider returned a 2xx response but
            // ZERO data lines (no content, no reasoning, no tool calls), the model
            if st.stream.sse_lines_seen == 0
                && st.full_content.trim().is_empty()
                && st.reasoning_buf.trim().is_empty()
                && st.native_tool_calls.is_empty()
            {
                let lc_provider = st.active_provider.to_lowercase();
                let hint = match lc_provider.as_str() {
                    "lemonade" => format!(
                        "Lemonade server returned an empty stream for model {:?} \
                         (HTTP 2xx, zero data lines). Verify the model is actually loaded — \
                         local servers accept the request but stream nothing when the named model \
                         isn't available. Check the Lemonade UI / server log and the exact model ID.",
                        st.active_model
                    ),
                    _ => format!(
                        "Provider {:?} returned an empty stream for model {:?} \
                         (2xx with zero data lines). The model may not be loaded on the server or \
                         the request format may be unsupported.",
                        st.active_provider, st.active_model
                    ),
                };
                println!("[AI] Empty stream from {} — failing loudly.", st.active_provider);
                self.emit_event("ai-error", json!({
                    "error": hint.clone(),
                    "provider": st.active_provider,
                    "model": st.active_model,
                    "kind": "empty_stream",
                }));
                return Err(anyhow!("{}", hint));
            }

        Ok(Flow::Next)
    }

    pub(crate) async fn read_stream(&self, st: &mut LoopState, iteration: usize) -> Result<Flow> {
        let response = st.response.take().expect("send_request stores the response");
            let mut stream = response.bytes_stream();
            sub!(self.begin_stream(st).await?);
            st.stream_stalled = false;
            // Token-level inter-token watchdog. The deadline is extended ONLY when
            // real output tokens arrive (content / reasoning / tool-call args) — never
            st.stream.token_deadline =
                std::time::Instant::now() + std::time::Duration::from_secs(COLD_START_SECS);
            // Monotonic fingerprint of everything that grows with generated tokens.
            // Keepalives/pings don't touch any of these, so they can't reset the clock.
            st.stream.max_activity = 0;
            // Degenerate-loop guard: last combined buffer length we scanned, so
            // the O(window·period) check only runs every ~600 new chars.
            st.stream.last_loop_scan_len = 0;
            loop {
                self.track_activity(st).await;

                lstep!(self.degenerate_check(st).await?);

                let now = std::time::Instant::now();
                lstep!(self.stall_check(st).await?);
                let wait = st.stream.token_deadline.saturating_duration_since(now);
                let chunk_result = match tokio::time::timeout(wait, stream.next()).await {
                    Ok(Some(r)) => r,
                    Ok(None) => break, // clean end of stream
                    Err(_) => {
                        // Timed out waiting for the next chunk within the remaining
                        // token budget. Loop back: real tokens (if any) were already
                        continue;
                    }
                };
                if let Some(msg) = self.stopped_message() {
                    println!("[AI] Stream interrupted by stop signal");
                    return Ok(Flow::Done(msg));
                }
                let chunk = match chunk_result {
                    Ok(c) => c,
                    Err(e) => {
                        println!("[{}] STREAM ERROR: {}. Model: {}, Provider: {}", st.request_id, e, st.active_model, st.active_provider);
                        // Transport died mid-generation: salvage the partial turn and
                        // let the loop recover. Only fail hard when nothing arrived.
                        if !st.full_content.trim().is_empty()
                            || !st.reasoning_buf.trim().is_empty()
                            || !st.native_tool_calls.is_empty()
                        {
                            st.stream_stalled = true;
                            break;
                        }
                        return Err(anyhow!("Inference stream interrupted: {}", e));
                    }
                };
                let text = String::from_utf8_lossy(&chunk);
                st.stream.line_buffer.push_str(&text);

                lstep!(self.ingest_lines(st, iteration).await?);
            }

        Ok(Flow::Next)
    }

    pub(crate) async fn begin_stream(&self, st: &mut LoopState) -> Result<Flow> {
            st.stream.line_buffer = String::new();
            
            // Progress tracking for local inference
            st.stream.start_time = std::time::Instant::now();
            st.stream.tokens_count = 0;
            st.stream.last_progress_emit = std::time::Instant::now();

            println!(
                "[{}] AI Stream started for provider: {}",
                st.request_id, st.active_provider
            );

            // Show the prefill/generation HUD for ALL local OpenAI-compat servers,
            // not just the native /api path. Without this a Lemonade turn looks frozen during the
            // (potentially minute-long) prompt prefill on weak GPUs.
            st.stream.emit_progress = matches!(
                st.active_provider.to_lowercase().as_str(),
                "antigravity" | "lemonade" | "huggingface"
                    | "vllm" | "lmstudio" | "lm-studio" | "lm_studio"
                    | "litellm" | "lite-llm" | "lite_llm"
            );

            if st.stream.emit_progress {
                self.emit_event("inference-progress", json!({
                    "progress": 2,
                    "status": "prefill",
                    "elapsed_secs": 0,
                    "tokens_per_sec": 0,
                    "remaining_secs": 0,
                    "message": "Evaluating prompt on local model (large prompts / weak GPUs can take a while before the first token)…"
                }));
            }

            {
                if let Some(msg) = self.stopped_message() {
                    println!("[AI] Loop interrupted by stop signal (mid-iteration)");
                    return Ok(Flow::Done(msg));
                }
            }

            // Set when the stream dies mid-turn (inter-token stall or transport
            // error after data already arrived). The partial turn is salvaged and
            // the model is asked to re-emit — the run is NOT killed.
        Ok(Flow::Next)
    }

    pub(crate) async fn parse_fallback_tools(&self, st: &mut LoopState) {
            // Fallback for tool calling if not using native tool_calls (supports MD-JSON and raw NDJSON)
            // Also runs when native_tool_calls is empty but content has JSON tool calls.
            let has_json_tools = !st.tools.is_empty() && st.chat_message.content.as_ref()
                .map(|c| c.as_str().contains("\"name\"") && c.as_str().contains("\"arguments\""))
                .unwrap_or(false);
            if !st.tools.is_empty() && (st.chat_message.tool_calls.is_none() || has_json_tools) {
                if let Some(ref content) = st.chat_message.content {
                    let content_str = content.as_str();
                    let parsed_tools = self.try_parse_markdown_tool_calls(content_str);
                    println!("[AI] Fallback parser: found {} tools in text content (native_was_none={})", parsed_tools.len(), st.chat_message.tool_calls.is_none());
                    if !parsed_tools.is_empty() {
                        if let Some(last_msg) = st.messages.last_mut() {
                            last_msg.tool_calls = Some(parsed_tools.clone());
                        }
                        st.chat_message.tool_calls = Some(parsed_tools);
                    } else {
                        // Cursor-style Apply: scan for annotated code blocks and auto-write them
                        let file_writes = self.try_extract_file_writes_from_text(content_str);
                        if !file_writes.is_empty() {
                            println!("[AutoApply] Extracted {} file write(s) from AI text response", file_writes.len());
                            if let Some(last_msg) = st.messages.last_mut() {
                                last_msg.tool_calls = Some(file_writes.clone());
                            }
                            st.chat_message.tool_calls = Some(file_writes);
                        }
                    }

                    // Phase 4: Detect and Set Task Plan
                    if let Some(steps) = self.try_parse_task_plan(content_str) {
                        println!("[AI] Detected new task plan with {} steps", steps.len());
                        self.task_planner.set_plan(steps).await;
                        self.emit_event("ai-task-plan-updated", self.task_planner.current_task_metadata().await);
                    }
                }
            }
    }

    pub(crate) async fn record_assistant(&self, st: &mut LoopState) {
            st.chat_message = ChatMessage {
                role: "assistant".to_string(),
                content: Some(MessageContent::Text(st.full_content.clone())),
                tool_calls: if st.native_tool_calls.is_empty() {
                    None
                } else {
                    Some(std::mem::take(&mut st.native_tool_calls))
                },
                tool_call_id: None,
                metadata: None,
            };

            st.messages.push(st.chat_message.clone());
            self.memory_store.store_message(&st.chat_message).await;

            // HARD CAP: same as tool result cap — keep messages bounded
            st.cap_messages();

            {
                let mut state = self.conversation_state.lock().await;
                *state = st.messages.clone();
            }
    }

    pub(crate) async fn promote_reasoning(&self, st: &mut LoopState) {
            // Thinking-model fallback: if the model streamed everything into
            // `reasoning_content` and produced no real content, promote the
            if st.full_content.trim().is_empty()
                && !st.reasoning_buf.trim().is_empty()
            {
                println!(
                    "[AI] Empty content but {} chars of reasoning — promoting reasoning to answer.",
                    st.reasoning_buf.len()
                );
                st.full_content = st.reasoning_buf.clone();
            }

            for tc in &mut st.native_tool_calls {
                tc.function.arguments = Self::sanitize_tool_arguments(&tc.function.arguments);
            }
    }

    pub(crate) async fn emit_final_progress(&self, st: &mut LoopState) {
            // Emit completion event with final stats for all local providers.
            if st.stream.emit_progress {
                let total_elapsed = st.stream.start_time.elapsed().as_secs();
                let final_tokens_per_sec = if total_elapsed > 0 { st.stream.tokens_count as f64 / total_elapsed as f64 } else { 0.0 };
                
                {
                    self.emit_event("inference-progress", serde_json::json!({
                        "progress": 100,
                        "tokens_per_sec": final_tokens_per_sec.round(),
                        "elapsed_secs": total_elapsed,
                        "remaining_secs": 0,
                        "status": "complete",
                        "total_tokens": st.stream.tokens_count
                    }));
                }
            }
    }

    pub(crate) async fn clean_thinking(&self, st: &mut LoopState) {
            // Unified thinking model handler — detect format from content, not model names.
            // This replaces all the ad-hoc per-model-family stripping logic.
            {
                let thinking_result = crate::domain::ai::thinking_handler::extract_thinking(
                    &st.full_content, &st.reasoning_buf
                );
                match thinking_result.format {
                    crate::domain::ai::thinking_handler::ThinkingFormat::None => {
                        // No thinking detected — content is plain
                    }
                    _ => {
                        // Thinking was extracted — emit as ai-thinking event
                        if !thinking_result.thinking.is_empty() {
                            self.emit_event("ai-thinking", json!({
                                "thought": &thinking_result.thinking
                            }));
                        }
                        // If clean content is empty, promote thinking as the answer
                        if thinking_result.clean_content.trim().is_empty()
                            && !thinking_result.thinking.trim().is_empty()
                        {
                            st.full_content = thinking_result.thinking;
                        } else {
                            st.full_content = thinking_result.clean_content;
                        }
                    }
                }
            }

            // Final safety net: if think/channel stripping (or an all-reasoning turn)
            // left content empty, promote the raw reasoning buffer as the assistant
            if st.full_content.trim().is_empty()
                && !st.reasoning_buf.trim().is_empty()
            {
                st.full_content = st.reasoning_buf.trim().to_string();
            }

            // Remember the best non-empty answer this run (survives later empty turns).
            if !st.full_content.trim().is_empty() {
                st.best_response = st.full_content.clone();
            }

            // Emit final full content for integrity and to stop thinking state
            self.emit_event("ai-content", json!({ "content": st.full_content.trim() }));
    }
}
