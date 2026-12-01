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

    pub(crate) async fn recall_context(&self, st: &mut LoopState) {
        // Retrieve relevant Kortex context based on the user's latest message.
        // This is already compact via retrieve_context (top-5 slots, ~800 chars max each).
        if !st.is_social_turn {
            if let Some(last_msg) = st.req.messages.last() {
                if let Some(content) = &last_msg.content {
                    let query = content.as_str();
                    if !query.is_empty() {
                        let relevant = self.memory_store.retrieve_context(query).await;
                        if !relevant.is_empty() {
                            st.project_memory.push_str(&format!(
                                "\n### RELEVANT PRIOR KNOWLEDGE:\n{}\n",
                                relevant
                            ));
                        }
                    }
                }
            }
        }

    }

    pub(crate) async fn knowledge_briefs(&self, st: &mut LoopState) {
        // Load Knowledge Briefs — query-relevant + recency-ranked, capped for
        // local models. Skip for social turns.
        if !st.is_social_turn {
            let kb_query = st.req
                .messages
                .iter()
                .rev()
                .find(|m| m.role == "user")
                .and_then(|m| m.content.as_ref().map(|c| c.as_str().to_string()))
                .unwrap_or_default();
            let kb_cap = if st.is_ultra_small { 200 } else if st.is_local_provider { 1000 } else { 5_000 };
            if let Ok(distilled) = self.knowledge_distiller.load_relevant(&kb_query, kb_cap) {
                if !distilled.is_empty() {
                    st.project_memory.push_str(&distilled);
                }
            }
        }

    }

    pub(crate) async fn brain_memory(&self, st: &mut LoopState) {
        // Load Global Brain Memory (Cached) - skip for social turns or ultra small models
        if !st.is_social_turn && !st.is_ultra_small {
            let mut cache = self.global_brain_cache.lock().await;
            if let Some(c) = &*cache {
                st.project_memory.push_str(c);
            } else {
                let mut brain_mem = String::new();
                let brain_file_cap = if st.is_local_provider { 400 } else { 2_500 };
                if let Ok(entries) = std::fs::read_dir(&self.brain_dir) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("md") {
                            if let Ok(content) = std::fs::read_to_string(&path) {
                                let name = path.file_name().unwrap_or_default().to_string_lossy();
                                let snippet = if content.len() > brain_file_cap {
                                    let t: String = content.chars().take(brain_file_cap).collect();
                                    format!("{}...", t)
                                } else {
                                    content
                                };
                                brain_mem.push_str(&format!("\n### Brain ({}):\n{}\n", name, snippet));
                            }
                        }
                    }
                }
                *cache = Some(brain_mem.clone());
                st.project_memory.push_str(&brain_mem);
            }
        }

    }

    pub(crate) async fn memory_files(&self, st: &mut LoopState) {
        st.project_memory = if st.is_social_turn {
            String::new()
        } else {
            let mut cache = self.workspace_memory_cache.lock().await;
            if let Some(c) = &*cache {
                c.clone()
            } else {
                let mut mem = String::new();
                let memory_files = ["MEMORY.md", "GEMINI.md", "AGENTS.md", "CLAUDE.md", ".agent/memory.md"];
                for file_name in memory_files {
                    let memory_path = st.root.join(file_name);
                    if memory_path.exists() {
                        if let Ok(content) = std::fs::read_to_string(&memory_path) {
                            let max_f = if st.is_ultra_small { 300 } else { 3000 };
                            let snippet = if content.len() > max_f {
                                format!("{}...(truncated)", truncate_bytes(&content, max_f))
                            } else { content };
                            mem.push_str(&format!("\n### Workspace Memory: {}\n{}\n", file_name, snippet));
                        }
                    }
                }
                
                // Inject file tree summary — skip for ultra-small models to limit prompt tokens
                let tree = self.memory_store.get_project_tree().await;
                if !tree.is_empty() && !st.is_ultra_small {
                    let display = tree.iter().take(50).cloned().collect::<Vec<_>>();
                    let tree_summary = format!(
                        "Project ({} files total, top 50 shown):\n{}{}",
                        tree.len(),
                        display.join("\n"),
                        if tree.len() > 50 { format!("\n... +{} more", tree.len() - 50) } else { String::new() }
                    );
                    mem.push_str(&format!("\n### codebase_index:\n{}\n", tree_summary));
                }

                *cache = Some(mem.clone());
                mem
            }
        };

    }

    pub(crate) async fn project_listing(&self, st: &mut LoopState) {
        (st.project_path, st.project_name, st.files_list) = {
            let root_inner = self.ai_tools.get_root_path();
            let path = root_inner.to_string_lossy().to_string();
            let name = root_inner
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "this project".to_string());

        let mut files = self.memory_store.get_project_tree().await;
        if files.is_empty() {
            // Fallback: root listing if index is dormant
            if let Ok(entries) = std::fs::read_dir(&root_inner) {
                for entry in entries.flatten() {
                    if let Ok(n) = entry.file_name().into_string() {
                        files.push(n);
                    }
                }
            }
        }
        files.sort();
        let list = files.join(", ");
        {
            let mut cache = self.project_files_cache.lock().await;
            *cache = Some(list.clone());
        }
        (path, name, list)
        };
        st.root = self.ai_tools.get_root_path();

    }
}
