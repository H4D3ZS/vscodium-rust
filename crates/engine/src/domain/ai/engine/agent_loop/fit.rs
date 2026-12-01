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
    pub(crate) async fn fit_context(&self, st: &mut LoopState, iteration: usize) {
            // --- LOCAL FAST-PATH (TRANSITION TO KNOWLEDGE MODE) ---
            // If this is Turn 0 of a small model, and the user prompt DOES NOT look like 
            // a command to write/run/test (no action verbs), we strip all tools.
            // This makes Turn 0 evaluation instant (no tool schemas).
            st.turn_tools = st.tools.clone();
            // A conversational / knowledge-only turn (no action verbs like write,
            // run, fix, test…) should never be *forced* to call a tool — that is
            // what makes a 27B model flail into a wall of garbage on "introduce
            // yourself". We keep the tools available (agentic capability intact)
            // but let tool_choice stay `auto` below so the model can just answer.
            let last_user_prompt = st.messages.iter().rev()
                .find(|m| m.role == "user")
                .and_then(|m| m.content.as_ref().map(|c| c.as_str()))
                .unwrap_or("");
            st.is_knowledge_only = !Self::looks_like_action_request(last_user_prompt);
            if st.is_knowledge_only && iteration == 0 {
                println!("[AI] Knowledge-only query — keeping tools available but not forcing a tool call.");
            }

            // local backends: preflight trim so pasted specs + tool schemas fit
            // inside num_ctx. Without this, small local models get the full 24K+
            // system prompt and silently produce empty streams.
            // ── Context budget (single source of truth; see context_budget.rs) ──
            // Fit the assembled prompt to the model's window before we pay to
            // send it: keep the system prompt + current turn, shed the oldest
            // tool results first. Runs for every provider — a cloud model just
            // has a much bigger window so `fit` is usually a no-op there.
            {
                use crate::domain::ai::context_budget::{self, ContextBudget};
                let out_reserve = st.req
                    .reasoning_budget
                    .map(|b| b as usize + 2_048)
                    .unwrap_or(if st.is_chat_mode { 1_536 } else { 4_096 });
                let budget = ContextBudget::resolve(
                    &st.active_model,
                    Self::recommended_num_ctx(&st.active_model),
                    out_reserve,
                );
                let tools_tokens = if st.tools.is_empty() {
                    0
                } else {
                    context_budget::estimate_tokens(&serde_json::to_string(&st.tools).unwrap_or_default())
                };
                let report = context_budget::fit(&mut st.messages, tools_tokens, budget);
                if report.dropped_messages > 0 || !report.fit {
                    println!(
                        "[AI] context budget: {} -> {} tok (ceiling {}, window {}, dropped {}{})",
                        report.before_tokens,
                        report.after_tokens,
                        report.ceiling,
                        report.window,
                        report.dropped_messages,
                        if report.fit { "" } else { ", STILL OVER" }
                    );
                    self.emit_event("ai-context-budget", serde_json::to_value(&report).unwrap_or_default());
                }
            }

    }

    pub(crate) async fn build_system_blocks(&self, st: &mut LoopState, iteration: usize) {
            // Transform messages to JSON format for the API request.
            //
            // Cloud providers (Anthropic) take a SINGLE top-level `system` field and
            // we drop every `system` message from the `messages` array below. The
            // pipeline injects SEVERAL system messages — the main agent prompt, the
            // Kortex AIM `### BRAIN` context, prior-memory (`hades_ctx`), and the
            // PLAN/REFLECTION directives. Taking only the *first* one (the old
            // behaviour) silently dropped the AIM brain on cloud models, which is why
            // AIM VFS worked on local models but not on Claude. Concatenate ALL
            // system messages so the full AIM context reaches the cloud model.
            st.system_msg = {
                let joined = st.messages
                    .iter()
                    .filter(|m| m.role == "system")
                    .filter_map(|m| m.content.as_ref().map(|c| c.as_str().trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                if joined.trim().is_empty() {
                    "You are Agentic Partner, the AI coding partner inside the IDE.".to_string()
                } else {
                    joined
                }
            };

            // Cacheable system blocks for Anthropic prompt caching. The stable block
            // (base prompt + tool-usage rules + AIM gist + memory — all computed ONCE per
            // task) is marked `cache_control: ephemeral` so iterations 2..N of the loop read
            // it from cache at ~0.1x input cost. The per-iteration volatile directives
            // (PLAN/REFLECTION/PHASE) go in a SECOND, uncached block so they never bust the
            // cached prefix. Anthropic caches a block only when it exceeds the model's
            // minimum (~1024 tokens); below that the marker is a harmless no-op.
            st.system_blocks = {
                let is_volatile = |s: &str| {
                    s.contains("[PLAN PHASE")
                        || s.contains("[REFLECTION CHECKPOINT]")
                        || s.contains("[PHASE:")
                        || s.contains("[PERSONA:")
                        || s.contains("[TASK PROGRESS]")
                        || s.contains("[ZERO-GREP ENFORCED]")
                };
                let mut stable: Vec<String> = Vec::new();
                let mut volatile: Vec<String> = Vec::new();
                for m in st.messages.iter().filter(|m| m.role == "system") {
                    if let Some(c) = m.content.as_ref() {
                        let t = c.as_str().trim().to_string();
                        if t.is_empty() { continue; }
                        if is_volatile(&t) { volatile.push(t); } else { stable.push(t); }
                    }
                }
                let stable_text = if stable.is_empty() {
                    "You are Agentic Partner, the AI coding partner inside the IDE.".to_string()
                } else {
                    stable.join("\n\n")
                };
                let mut blocks = vec![json!({
                    "type": "text",
                    "text": stable_text,
                    "cache_control": { "type": "ephemeral" }
                })];
                if !volatile.is_empty() {
                    blocks.push(json!({ "type": "text", "text": volatile.join("\n\n") }));
                }
                blocks
            };
    }
}
