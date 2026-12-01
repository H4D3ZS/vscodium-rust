use super::slash::SlashResult;
use super::{sub, Flow, LoopState, PromptParts, ToolRun};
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

    pub(crate) async fn merge_history(&self, st: &mut LoopState) -> Result<Flow> {
        // 1. Handle Slash Commands
        if let Some(msg) = st.messages.last() {
            if let Some(content) = &msg.content {
                let cmd_text = content.as_str().trim().to_string();
                match self.handle_slash_command(&cmd_text, &mut st.messages).await? {
                    SlashResult::Handled(response) => return Ok(Flow::Done(response)),
                    SlashResult::Continue => {}
                }
            }
        }

        // 2. Stateful Merging, Context Trimming & Persistence Recovery
        {
            let mut state = self.conversation_state.lock().await;
            
            // If local state is empty but we have persistent history, load it
            if state.is_empty() {
                let persistent_msgs = self.memory_store.get_messages().await;
                if !persistent_msgs.is_empty() {
                    // Cap at 30 messages to prevent loading huge histories
                    let capped: Vec<_> = persistent_msgs.into_iter().rev().take(30).rev().collect();
                    println!("[Kortex] Restoring {} messages from persistent session", capped.len());
                    *state = capped;
                }
            }

            if st.messages.len() == 1 {
                state.append(&mut st.messages);
                st.messages = std::mem::take(&mut *state);
            } else if st.messages.len() < state.len() && st.messages.iter().all(|m| m.role == "user" || m.content.as_ref().map(|c| c.to_text().contains("Audit")).unwrap_or(false)) {
                // Frontend sent a short prompt sequence; preserve rich history in state
                if let Some(last_user) = std::mem::take(&mut st.messages).into_iter().rev().find(|m| m.role == "user") {
                    state.push(last_user);
                }
                st.messages = state.clone();
            } else {
                *state = st.messages.clone();
            }
        }
        // Scale context limit to the model's actual context window.
        // local models: use num_ctx * ~4 chars/token as the budget.
        // Cloud models: 500k chars (generous, they handle it).
        let context_limit = if st.is_local_provider {
            let num_ctx = Self::recommended_num_ctx(&st.req.model);
            // Reserve ~1/3 of context for system prompt + new response.
            // Remaining 2/3 available for conversation history.
            (num_ctx * 2 / 3) * 4 // rough chars/token estimate
        } else {
            500_000
        };
        st.messages = self.trim_context(std::mem::take(&mut st.messages), context_limit).await;
        {
            let mut state = self.conversation_state.lock().await;
            *state = st.messages.clone();
        }

        Ok(Flow::Next)
    }

    pub(crate) async fn explore_context(&self, st: &mut LoopState) {
        
        st.messages = st.req.messages.clone();

        // ── Auto-delegate exploration (FastContext two-agent, Cursor-style) ──
        // Before the solver's first turn, a dedicated explorer subagent locates
        // relevant code; we inject compact citations so the main agent reasons on
        // clean evidence instead of burning tokens on its own read/grep sweeps.
        // Best-effort — any failure is swallowed and the run proceeds normally.
        {
            let mode_l = st.req.mode.as_deref().unwrap_or("").to_lowercase();
            let agentic = matches!(
                mode_l.as_str(),
                "agent" | "planning" | "plan" | "sentient" | "autonomous" | "harness" | "security" | "bugbounty" | "verify"
            ) || mode_l.contains("agent");
            let task = st.req.messages.iter().rev()
                .find(|m| m.role == "user")
                .and_then(|m| m.content.as_ref())
                .map(|c| c.as_str().to_string())
                .unwrap_or_default();
            let words = task.split_whitespace().count();
            let trimmed = task.trim_start();
            let trivial = trimmed.starts_with('[') || trimmed.starts_with('/');
            if agentic && st.req.autonomous && !trivial && !st.is_social_turn && words >= 6 {
                let call_id = uuid::Uuid::new_v4().to_string();
                self.emit_event("ai-tool-call", json!({
                    "name": "explore_repository",
                    "args": json!({ "query": task.chars().take(200).collect::<String>() }).to_string(),
                    "call_id": call_id,
                }));
                let explore = self.ai_tools
                    .explore_repository(json!({ "query": task, "max_results": 12 }))
                    .await;
                let res_val = explore.as_ref().map(|v| v.clone()).unwrap_or_else(|e| json!({ "error": e.to_string() }));
                self.emit_event("ai-tool-result", json!({
                    "name": "explore_repository",
                    "result": res_val.to_string(),
                    "blocked": false,
                    "call_id": call_id,
                }));
                if let Ok(v) = explore {
                    let citations = v.get("citations").and_then(|c| c.as_array()).cloned().unwrap_or_default();
                    if !citations.is_empty() {
                        let mut ctx = String::from(
                            "Relevant code located by the repository explorer subagent. \
                             Use these as your starting evidence (read more only as needed):\n");
                        for c in citations.iter().take(12) {
                            let p = c.get("path").and_then(|x| x.as_str()).unwrap_or("");
                            let lr = c.get("line_range").and_then(|x| x.as_str()).unwrap_or("");
                            let cx = c.get("context").and_then(|x| x.as_str()).unwrap_or("");
                            ctx.push_str(&format!(
                                "- {}{}{}\n",
                                p,
                                if lr.is_empty() { String::new() } else { format!(":{}", lr) },
                                if cx.is_empty() { String::new() } else { format!("  — {}", cx.chars().take(100).collect::<String>()) },
                            ));
                        }
                        st.messages.push(crate::ai_engine::ChatMessage {
                            role: "system".to_string(),
                            content: Some(crate::ai_engine::MessageContent::Text(ctx)),
                            tool_calls: None,
                            tool_call_id: None,
                            metadata: None,
                        });
                        println!("[EXPLORE] Auto-delegate injected {} citations", citations.len());
                    }
                }
            }
        }

    }
}
