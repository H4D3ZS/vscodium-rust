use super::{sub, Flow, LoopState, ToolRun, COLD_START_SECS, WARM_TOKEN_SECS};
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

    pub(crate) async fn parse_anthropic_blocks(&self, st: &mut LoopState, val: &Value, delta_to_emit: &mut Option<String>) {
                        // Anthropic streaming: content_block_start starts a tool_use block
                        if val["type"] == "content_block_start" {
                            let block = &val["content_block"];
                            if block["type"] == "tool_use" {
                                let idx = val["index"].as_u64().unwrap_or(0) as usize;
                                let id = block["id"].as_str().unwrap_or("").to_string();
                                let name = block["name"].as_str().unwrap_or("").to_string();
                                st.stream.anthropic_tool_builders.insert(idx, (id, name, String::new()));
                            }
                            // Anthropic streaming: thinking content blocks
                            if block["type"] == "thinking" {
                                self.emit_event("ai-thinking", json!({ "thought": "(thinking...)" }));
                            }
                        }
                        // Anthropic streaming: content_block_delta accumulates tool input JSON OR thinking text
                        else if val["type"] == "content_block_delta" {
                            let delta = &val["delta"];
                            if delta["type"] == "input_json_delta" {
                                let idx = val["index"].as_u64().unwrap_or(0) as usize;
                                if let Some(partial) = delta["partial_json"].as_str() {
                                    if let Some(builder) = st.stream.anthropic_tool_builders.get_mut(&idx) {
                                        builder.2.push_str(partial);
                                    }
                                }
                            }
                            // Anthropic thinking content blocks
                            if delta["type"] == "thinking" {
                                if let Some(text) = delta["thinking"].as_str() {
                                    self.emit_event("ai-thinking", json!({ "thought": text }));
                                    st.reasoning_buf.push_str(text);
                                }
                            }
                            // Regular text content blocks
                            if let Some(text) = delta["text"].as_str() {
                                st.full_content.push_str(text);
                                *delta_to_emit = Some(text.to_string());
                                if let Ok(mut b) = self.chat_stream_buf.lock() {
                                    b.push_str(text);
                                }
                                if let Some(ref cb) = st.on_chunk {
                                    cb(text);
                                }
                            }
                        }
                        // Anthropic streaming: content_block_stop finalizes the tool call
                        else if val["type"] == "content_block_stop" {
                            let idx = val["index"].as_u64().unwrap_or(0) as usize;
                            if let Some((id, name, args)) = st.stream.anthropic_tool_builders.remove(&idx) {
                                if !name.is_empty() {
                                    st.native_tool_calls.push(ToolCall {
                                        id,
                                        type_field: "function".to_string(),
                                        function: ToolFunction {
                                            name,
                                            arguments: args,
                                        },
                                        context: None,
                                    });
                                }
                            }
                        }
                        // Anthropic non-streaming tool_use (fallback for non-streaming responses)
                        else if val["type"] == "tool_use" {
                            if let (Some(id), Some(name)) =
                                (val["id"].as_str(), val["name"].as_str())
                            {
                                st.native_tool_calls.push(ToolCall {
                                    id: id.to_string(),
                                    type_field: "function".to_string(),
                                    function: ToolFunction {
                                        name: name.to_string(),
                                        arguments: val["input"].to_string(),
                                    },
                                    context: None,
                                });
                            }
                        }

    }

    pub(crate) async fn parse_stream_tool_calls(&self, st: &mut LoopState, val: &Value, delta_to_emit: &mut Option<String>, iteration: usize) {
                        // Extract native tool calls (OpenAI-compatible streaming style).
                        if let Some(tool_calls) =
                            val["choices"][0]["delta"]["tool_calls"].as_array()
                        {
                            for tc in tool_calls {
                                let index = tc["index"].as_u64().unwrap_or(0) as usize;
                                while st.native_tool_calls.len() <= index {
                                    st.native_tool_calls.push(ToolCall {
                                        id: String::new(),
                                        type_field: "function".to_string(),
                                        function: ToolFunction {
                                            name: String::new(),
                                            arguments: String::new(),
                                        },
                                        context: None,
                                    });
                                }

                                let current_tc = &mut st.native_tool_calls[index];
                                if let Some(id) = tc["id"].as_str() {
                                    current_tc.id.push_str(id);
                                }
                                if let Some(name) = tc["function"]["name"].as_str() {
                                    current_tc.function.name.push_str(name);
                                }
                                if let Some(args) = tc["function"]["arguments"].as_str() {
                                    current_tc.function.arguments.push_str(args);
                                }
                            }
                        }
                        // Extract native /api /api/chat tool calls.
                        //
                        // This is the critical path for local and remote native /api servers
                        // servers that return chunks shaped like:
                        // { "message": { "tool_calls": [{ "function": { ... } }] } }
                        //
                        // Before this, capable Qwen/DeepSeek/MoE models could
                        // choose a tool successfully and the IDE would ignore it,
                        // making the agent look alive while doing nothing.
                        if let Some(tool_calls) = val["message"]["tool_calls"].as_array() {
                            for tc in tool_calls {
                                let function = &tc["function"];
                                let name = function["name"]
                                    .as_str()
                                    .or_else(|| tc["name"].as_str())
                                    .unwrap_or("")
                                    .to_string();
                                if name.trim().is_empty() {
                                    continue;
                                }

                                let args_value = function
                                    .get("arguments")
                                    .or_else(|| tc.get("arguments"))
                                    .cloned()
                                    .unwrap_or_else(|| json!({}));
                                let arguments = match args_value {
                                    Value::String(s) => s,
                                    other => other.to_string(),
                                };

                                let id = tc["id"]
                                    .as_str()
                                    .map(|s| s.to_string())
                                    .unwrap_or_else(|| {
                                        format!(
                                            "local_call_{}_{}",
                                            iteration,
                                            st.native_tool_calls.len() + 1
                                        )
                                    });

                                st.native_tool_calls.push(ToolCall {
                                    id,
                                    type_field: "function".to_string(),
                                    function: ToolFunction { name, arguments },
                                    context: None,
                                });
                            }
                        }
    }

    pub(crate) async fn parse_anthropic_text(&self, st: &mut LoopState, val: &Value, delta_to_emit: &mut Option<String>) {
                        // Anthropic: prompt-cache telemetry. message_start carries token
                        // usage incl. cache_read (billed ~0.1x) and cache_creation (~1.25x).
                        // Lets you VERIFY caching works — cache_read climbs across a loop's
                        // iterations once the stable prefix is warm. NOTE: this only applies
                        // to the API (x-api-key, pay-per-token) path, not the claude.ai
                        // subscription/WebUI path, which isn't billed per token.
                        if val["type"] == "message_start" {
                            let usage = &val["message"]["usage"];
                            let input = usage["input_tokens"].as_u64().unwrap_or(0);
                            let cache_read = usage["cache_read_input_tokens"].as_u64().unwrap_or(0);
                            let cache_write = usage["cache_creation_input_tokens"].as_u64().unwrap_or(0);
                            if cache_read > 0 || cache_write > 0 {
                                println!(
                                    "[CACHE] anthropic: input={} cache_read={} cache_write={} (read ~0.1x, write ~1.25x)",
                                    input, cache_read, cache_write
                                );
                            } else {
                                println!("[CACHE] anthropic: input={} (no cache this turn)", input);
                            }
                            self.emit_event("ai-cache-usage", json!({
                                "provider": "anthropic",
                                "input_tokens": input,
                                "cache_read_input_tokens": cache_read,
                                "cache_creation_input_tokens": cache_write,
                            }));
                        }
                        // Anthropic format
                        if val["type"] == "content_block_delta" {
                            if let Some(content) = val["delta"]["text"].as_str() {
                                st.full_content.push_str(content);
                                *delta_to_emit = Some(content.to_string());
                                if let Ok(mut b) = self.chat_stream_buf.lock() {
                                    b.push_str(content);
                                }
                                if let Some(ref cb) = st.on_chunk {
                                    cb(content);
                                }
                            }
                        }

    }

    pub(crate) async fn parse_native_chat(&self, st: &mut LoopState, val: &Value, delta_to_emit: &mut Option<String>) {
                        // native /api /api/chat — thinking models stream `message.thinking`
                        // long before `message.content`; without this the UI looks frozen for minutes.
                        if let Some(thinking) = val["message"]["thinking"].as_str() {
                            if !thinking.is_empty() {
                                self.emit_event("ai-thinking", json!({ "thought": thinking }));
                                st.reasoning_buf.push_str(thinking);
                                const MAX_REASONING_BUF: usize = 256_000;
                                drain_front_to_cap(&mut st.reasoning_buf, MAX_REASONING_BUF);
                                st.stream.tokens_count += thinking.chars().count().max(1) / 4;

                                // Stream thinking tokens to UI so user sees live progress
                                push_chat_stream(&self.chat_stream_buf, thinking);
                                if let Some(ref cb) = st.on_chunk {
                                    cb(&format!("<think>{}</think>", thinking));
                                }

                                if st.stream.emit_progress
                                    && st.stream.last_progress_emit.elapsed().as_millis() >= 250
                                {
                                    let elapsed = st.stream.start_time.elapsed().as_secs();
                                    self.emit_event("inference-progress", json!({
                                        "progress": 15,
                                        "status": "thinking",
                                        "elapsed_secs": elapsed,
                                        "tokens_per_sec": 0,
                                        "remaining_secs": 0,
                                    }));
                                    st.stream.last_progress_emit = std::time::Instant::now();
                                }
                            }
                        }
                        // native /api format — answer tokens
                        if let Some(content) = val["message"]["content"].as_str() {
                            if content.is_empty() {
                                // thinking-only chunk; already handled above
                            } else {
                            st.full_content.push_str(content);
                            *delta_to_emit = Some(content.to_string());
                            st.stream.tokens_count += content.chars().count() / 4;

                            push_chat_stream(&self.chat_stream_buf, content);
                            if let Some(ref cb) = st.on_chunk {
                                cb(content);
                            }
                            
                            // Emit progress every 500ms for local inference (native format)
                            if st.stream.emit_progress && st.stream.last_progress_emit.elapsed().as_millis() >= 500 {
                                let elapsed = st.stream.start_time.elapsed().as_secs();
                                let tokens_per_sec = if elapsed > 0 { st.stream.tokens_count as f64 / elapsed as f64 } else { 1.0 };
                                let estimated_total_tokens = st.stream.tokens_count * 3;
                                let remaining_secs = ((estimated_total_tokens - st.stream.tokens_count) as f64 / tokens_per_sec).max(0.0);
                                
                                let progress_pct = ((st.stream.tokens_count as f64 / estimated_total_tokens as f64) * 100.0).min(99.0) as u32;
                                
                                self.emit_event("inference-progress", serde_json::json!({
                                    "progress": progress_pct,
                                    "tokens_per_sec": tokens_per_sec.round(),
                                    "elapsed_secs": elapsed,
                                    "remaining_secs": remaining_secs.round(),
                                    "status": "generating"
                                }));

                                st.stream.last_progress_emit = std::time::Instant::now();
                            }
                            }
                        }
    }

    pub(crate) async fn emit_stream_progress(&self, st: &mut LoopState, val: &Value, delta_to_emit: &mut Option<String>) {
                        // Capture local engine timings (predicted_per_second, prompt_per_second, MTP draft acceptance, cache hits)
                        if let Some(timings) = val.get("timings") {
                            if let Some(ref cb) = st.on_chunk {
                                cb(&format!("[METRICS:{}]", timings));
                            }
                        }
                            
                        // Emit live stats every 250ms for local inference
                        if st.stream.emit_progress && st.stream.last_progress_emit.elapsed().as_millis() >= 250 {
                            let elapsed = st.stream.start_time.elapsed().as_secs_f64();
                            let tokens_per_sec = if elapsed > 0.05 { st.stream.tokens_count as f64 / elapsed } else { 0.0 };
                            let estimated_total_tokens = st.stream.tokens_count * 3; // Rough estimate: we're ~30% through
                            let remaining_secs = if tokens_per_sec > 0.1 { ((estimated_total_tokens.saturating_sub(st.stream.tokens_count)) as f64 / tokens_per_sec).max(0.0) } else { 0.0 };
                            
                            let progress_pct = if estimated_total_tokens > 0 { ((st.stream.tokens_count as f64 / estimated_total_tokens as f64) * 100.0).min(99.0) as u32 } else { 0 };
                            
                            self.emit_event("inference-progress", serde_json::json!({
                                "progress": progress_pct,
                                "tokens_per_sec": tokens_per_sec.round(),
                                "elapsed_secs": elapsed.round() as u64,
                                "remaining_secs": remaining_secs.round(),
                                "status": "generating"
                            }));

                            if let Some(ref cb) = st.on_chunk {
                                cb(&format!("[STREAM_STATS:{{\"tokens\":{},\"tps\":{:.1},\"elapsed\":{:.1}}}]", st.stream.tokens_count, tokens_per_sec, elapsed));
                            }

                            st.stream.last_progress_emit = std::time::Instant::now();
                        }
    }

    pub(crate) async fn parse_openai_delta(&self, st: &mut LoopState, val: &Value, delta_to_emit: &mut Option<String>) {
                        // OpenAI v1 format — ONLY if not already handled by native /api
                        if val["message"]["content"].is_null() {
                            if let Some(content) = val["choices"][0]["delta"]["content"].as_str() {
                                if !content.is_empty() {
                                    st.full_content.push_str(content);
                                    *delta_to_emit = Some(content.to_string());
                                    st.stream.tokens_count += content.chars().count() / 4;

                                    push_chat_stream(&self.chat_stream_buf, content);
                                    if let Some(ref cb) = st.on_chunk {
                                        cb(content);
                                    }
                                }
                            }
                        }
                        // Lemonade reasoning_content format (thinking models)
                        if let Some(reasoning) = val["choices"][0]["delta"]["reasoning_content"].as_str() {
                            if !reasoning.is_empty() {
                                self.emit_event("ai-thinking", json!({ "thought": reasoning }));
                                st.reasoning_buf.push_str(reasoning);
                                // Cap the in-turn reasoning buffer — a verbose thinking
                                // model (GLM / Qwen-MTP) can otherwise grow it to
                                // hundreds of MB in one turn (backend RSS spike). Keep
                                // the tail; only used for promotion when content empty.
                                const MAX_REASONING_BUF: usize = 256_000;
                                drain_front_to_cap(&mut st.reasoning_buf, MAX_REASONING_BUF);
                                st.stream.tokens_count += reasoning.chars().count() / 4;

                                // Stream reasoning to the UI so the user sees live
                                // progress instead of a frozen "Thinking..." state.
                                // For thinking models the reasoning IS the visible content.
                                push_chat_stream(&self.chat_stream_buf, reasoning);
                                if let Some(ref cb) = st.on_chunk {
                                    cb(&format!("<think>{}</think>", reasoning));
                                }
                            }
                        }
                        // Lemonade non-streaming: content in message.reasoning_content
                        if let Some(reasoning) = val["message"]["reasoning_content"].as_str() {
                            if !reasoning.is_empty() && st.full_content.is_empty() {
                                st.full_content.push_str(reasoning);
                                *delta_to_emit = Some(reasoning.to_string());
                                st.stream.tokens_count += reasoning.chars().count() / 4;
                                if let Ok(mut b) = self.chat_stream_buf.lock() {
                                    b.push_str(reasoning);
                                }
                                if let Some(ref cb) = st.on_chunk {
                                    cb(&format!("<think>{}</think>", reasoning));
                                }
                            }
                        }

    }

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
                        self.parse_anthropic_text(st, &val, &mut delta_to_emit).await;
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
                        } else if let Some(thought) =
                            val["choices"][0]["delta"]["reasoning_content"].as_str()
                        {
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
                // into punctuation / line-noise (the "morse code" failure on a
                // low-bit quant). Scan whichever buffer is carrying the
                // generation; on a hit, drop the bad tail (keep the clean
                // prefix) and salvage the turn via the stall path.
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
}
