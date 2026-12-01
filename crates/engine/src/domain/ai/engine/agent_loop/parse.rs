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
            if st.messages.len() > 20 {
                let sys = st.messages.iter().position(|m| m.role == "system")
                    .and_then(|i| st.messages.get(i).cloned());
                let keep_from = st.messages.len().saturating_sub(15);
                let kept: Vec<ChatMessage> = st.messages.drain(keep_from..).collect();
                st.messages.clear();
                if let Some(s) = sys { st.messages.push(s); }
                st.messages.extend(kept);
            }

            {
                let mut state = self.conversation_state.lock().await;
                *state = st.messages.clone();
            }

    }
}
