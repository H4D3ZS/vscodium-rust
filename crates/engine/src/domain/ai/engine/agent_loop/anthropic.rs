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
                        Self::anthropic_tool_result(m, &mut pending_tool_results);
                    } else if m.role == "assistant" {
                        Self::anthropic_assistant(m, &mut anthropic_messages);
                    } else {
                        Self::anthropic_user(m, &mut anthropic_messages);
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

    fn anthropic_tool_result(m: &ChatMessage, pending_tool_results: &mut Vec<Value>) {
                        // Anthropic tool results must be batched into a user message
                        let result_text = m.content.as_ref().map(|c| c.to_text()).unwrap_or_default();
                        pending_tool_results.push(json!({
                            "type": "tool_result",
                            "tool_use_id": m.tool_call_id.clone().unwrap_or_default(),
                            "content": result_text
                        }));
    }

    fn anthropic_assistant(m: &ChatMessage, anthropic_messages: &mut Vec<Value>) {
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
    }

    fn anthropic_user(m: &ChatMessage, anthropic_messages: &mut Vec<Value>) {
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
