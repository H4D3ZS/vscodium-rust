use super::{lstep, sub, Flow, LoopState, ToolRun, COLD_START_SECS, WARM_TOKEN_SECS};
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
    pub(crate) async fn promote_reasoning(&self, st: &mut LoopState) {
            // Thinking-model fallback: if the model streamed everything into
            // `reasoning_content` and produced no real content, promote the
            // reasoning as the assistant message content. For thinking models
            // (Qwen3.5-MTP, etc.) the reasoning IS the visible content — the
            // model chose to put its output in reasoning_content instead of
            // content. Tool calls can still fire normally alongside this.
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
            // message content. Runs AFTER stripping, so it also recovers content the
            // stripper consumed. Tool calls still execute normally.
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
