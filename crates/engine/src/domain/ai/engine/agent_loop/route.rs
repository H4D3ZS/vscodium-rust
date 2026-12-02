use super::{Flow, LoopState};
use crate::domain::ai::engine::sentient::Sentient;
use crate::domain::ai::engine::types::*;
use anyhow::Result;
use serde_json::json;

/// Never cut a user turn below this many characters.
const MIN_USER_CHARS: usize = 2_000;

impl Sentient {
    pub(crate) async fn phase_telemetry(&self, st: &mut LoopState, iteration: usize) {
        // 1. PHASE TRACKING & TELEMETRY
        if st.req.mode.as_deref() == Some("Sentient")
            || st.req.mode.as_deref() == Some("Autonomous")
        {
            let architect_recon = if st.aim_indexed_files > 0 {
                "Use `get_symbol_graph` and the ### BRAIN map — do NOT list_files/grep to orient."
            } else {
                "Use `get_symbol_graph` and `list_files` to map out dependencies."
            };
            let architect_msg = format!(
                    "SYSTEM: [PERSONA: ARCHITECT] You are the Lead Architect. Conduct a deep-dive research of the current project state. {architect_recon} Your goal is to identify tech debt and create a mission plan before any code is written."
                );
            let (phase, status, system_instruction) = match iteration {
                    0 => ("ANALYZE", "Architect scanning project structure...", architect_msg),
                    1 => ("PLAN", "Architect drafting technical implementation strategy...",
                          "SYSTEM: [PERSONA: ARCHITECT] Based on your analysis, use `create_mission_plan` to document your strategy in `task.md`. Ensure every task has a verification step.".to_string()),
                    2..=15 => ("EXECUTE", "Implementer applying surgical patches...",
                          "SYSTEM: [PERSONA: IMPLEMENTER] You are the Senior Implementer. To edit a file: (1) Call search_replace_edit with the SEARCH/REPLACE blocks. (2) Immediately call apply_shadow_patch on the same path to commit the change to disk. Or use write_to_file for new files. DO NOT stop after staging — always apply. Use patch_file_content for line-range edits.".to_string()),
                    16..=25 => ("VERIFY", "Auditor running regressions and validating consistency...",
                          "SYSTEM: [PERSONA: AUDITOR] You are the QA Auditor. Implement verification gates using `verify_implementation`. If tests fail, you MUST report back for re-reasoning. Do not allow 'MISSION_ACCOMPLISHED' until build/tests pass.".to_string()),
                    _ => ("REPORT", "Compiling results and distilling lessons...",
                          "SYSTEM: [PHASE: REPORT] Task lifecycle ending. Summarize accomplishments and record architectural decisions via `save_knowledge_brief`.".to_string()),
                };

            println!(
                "[SENTIENT-CORE] Entering Phase: {} | Iteration: {}",
                phase, iteration
            );
            self.emit_event(
                "task-phase-update",
                json!({
                    "phase": phase,
                    "status": status,
                    "iteration": iteration,
                    "max_iterations": st.max_iterations
                }),
            );

            // Update or Insert phase-specific constraint
            let phase_msg_content = Some(MessageContent::Text(format!(
                "### [PHASE: {}] {}\nINSTRUCTION: {}",
                phase, status, system_instruction
            )));
            if let Some(existing_phase) = st.messages.iter_mut().find(|m| {
                m.role == "system"
                    && m.content
                        .as_ref()
                        .map(|c| c.as_str().contains("[PHASE:"))
                        .unwrap_or(false)
            }) {
                existing_phase.content = phase_msg_content;
            } else {
                st.messages.push(ChatMessage {
                    role: "system".to_string(),
                    content: phase_msg_content,
                    ..Default::default()
                });
            }
        }

        println!(
            "[AI] Iteration {}: Provider={}, Model={}",
            iteration, st.active_provider, st.active_model
        );
    }

    pub(crate) async fn inject_plan_directive(&self, st: &mut LoopState, _iteration: usize) {
        // Inject the one-shot PLAN-phase directive for the planner's iter-0. Downstream
        // try_parse_task_plan() lifts <TASK_PLAN> into the task-planner UI. The directive
        if !st.is_chat_mode
            && st.advisor_plan_phase
            && !st.messages.iter().any(|m| {
                m.role == "system"
                    && m.content
                        .as_ref()
                        .map(|c| c.as_str().contains("[PLAN PHASE"))
                        .unwrap_or(false)
            })
        {
            let plan_recon = if st.aim_indexed_files > 0 {
                "you MAY use read-only tools (view_file, aim_query_spans, semantic_search, find_symbols) \
                     to read specific files — do NOT list_files/grep to orient; ### BRAIN already has the tree"
            } else {
                "you MAY use read-only recon tools (view_file, grep, list_files, search_codebase, find_symbols) \
                     to ground the plan in real code"
            };
            st.messages.push(ChatMessage {
                    role: "system".to_string(),
                    content: Some(MessageContent::Text(format!(
                        "### [PLAN PHASE — deep reasoning]\nYou are the PLANNER. Do NOT edit files \
                         or run mutating commands in this turn. First reason deeply about the user's \
                         request and the codebase; {plan_recon}. \
                         Then output a numbered implementation plan between <TASK_PLAN> and </TASK_PLAN>. \
                         Each step must name the concrete file(s) to touch and end with an explicit \
                         verification step (e.g. `cargo check`, `npm run typecheck`, or a test). Do not \
                         write implementation code in this message — execution happens next."
                    ))),
                    ..Default::default()
                });
        }
    }

    pub(crate) async fn detect_compat(&self, st: &mut LoopState) {
        st.openai_compat = if st.active_provider.to_lowercase() == "lemonade" {
            true // Lemonade is OpenAI-compatible only (/api/v1/chat/completions)
        } else if st.active_provider.to_lowercase() == "kortex"
            || st.active_provider.to_lowercase() == "llama-server"
            || st.active_provider.to_lowercase() == "llamaserver"
            || st.active_provider.to_lowercase() == "prism"
        {
            true // Kortex / Prism llama-server uses OpenAI-compatible API (/v1/chat/completions)
        } else if st.active_provider.to_lowercase() == "openmodel" {
            false // OpenModel uses Anthropic-compatible format for DeepSeek
        } else if st.active_provider.to_lowercase() == "huggingface" {
            true // Hugging Face uses OpenAI-compatible API
        } else if st.active_provider.to_lowercase() == "modelscope"
            || st.active_provider.to_lowercase() == "qwen-ambassador"
        {
            true // ModelScope (Qwen Ambassador) uses OpenAI-compatible API
        } else {
            false
        };
    }

    pub(crate) async fn fit_tool_results(&self, st: &mut LoopState) {
        // Tool result budget: sized for model context window
        let tool_budget = if st.is_small_model {
            let mc = Self::parse_model_param_count(&st.active_model.to_lowercase()).unwrap_or(0);
            if mc >= 14
                || st.active_model.to_lowercase().contains("14b")
                || st.active_model.to_lowercase().contains("15b")
            {
                crate::agent_harness::MEDIUM_MODEL_TOOL_RESULT_CHAR_BUDGET
            } else {
                crate::agent_harness::SMALL_MODEL_TOOL_RESULT_CHAR_BUDGET
            }
        } else {
            crate::agent_harness::DEFAULT_TOOL_RESULT_CHAR_BUDGET
        };
        crate::agent_harness::apply_tool_result_budget(&mut st.messages, tool_budget);

        // Compress old tool results for small models
        if st.is_small_model {
            let mc = Self::parse_model_param_count(&st.active_model.to_lowercase()).unwrap_or(0);
            let keep = if mc >= 14
                || st.active_model.to_lowercase().contains("14b")
                || st.active_model.to_lowercase().contains("15b")
            {
                6
            } else {
                4
            };
            crate::agent_harness::compress_old_tool_results(&mut st.messages, keep);
        }
    }

    pub(crate) async fn select_route(&self, st: &mut LoopState, iteration: usize) -> Result<Flow> {
        // Always honor the user's chosen provider+model.
        st.active_provider = st.req.provider.clone();
        st.active_model = st.req.model.clone();

        // 1. Advisor (Planner) Delegation: route iteration 0 to a stronger model for
        // deep reasoning/planning, then let the executor (req.model) carry out the plan.
        // The advisor spec is "provider|model" (hybrid auto-detect) or a bare model name.
        st.was_advisor_iteration = false;
        st.advisor_plan_phase = false;
        if iteration == 0 && !st.is_chat_mode {
            let advisor = self.advisor_model.lock().await;
            if let Some(model_spec) = advisor.as_ref() {
                let (adv_provider, adv_model) = match model_spec.split_once('|') {
                    Some((p, m)) => (Some(p.to_string()), m.to_string()),
                    None => (None, model_spec.clone()),
                };
                println!(
                    "[AI] Planner active. Delegating iteration 0 to: {} (provider override: {:?})",
                    adv_model, adv_provider
                );
                st.active_model = adv_model.clone();
                st.was_advisor_iteration = true;
                if let Some(p) = adv_provider {
                    st.active_provider = p.to_lowercase();
                } else if adv_model.to_lowercase().contains("claude-opus-4-8") {
                    st.active_provider = "highwayapi".to_string();
                } else if adv_model.to_lowercase().contains("claude")
                    && !adv_model.to_lowercase().contains(".gguf")
                    && !adv_model.to_lowercase().contains("-gguf")
                {
                    // Only route to Anthropic if the model is NOT a local GGUF file
                    st.active_provider = "anthropic".to_string();
                }
                // Hybrid PLAN phase: when the user asked for action, the planner's job on
                // iter-0 is to produce a deep structured plan — recon allowed, edits deferred.
                st.advisor_plan_phase = st.prompt_demands_action;
            }
        }

        Ok(Flow::Next)
    }

    /// Still over the ceiling after dropping history: shed the system prompt's optional
    /// context (repo map, then memory/knowledge sections, last first), and only then cut
    /// the middle out of the latest user message.
    fn shrink_prompt(st: &mut LoopState, tools_tokens: usize, ceiling: usize) {
        use crate::domain::ai::context_budget::{messages_tokens, truncate_middle};
        let over = |st: &LoopState| messages_tokens(&st.messages) + tools_tokens > ceiling;
        let set_system = |st: &mut LoopState, f: &dyn Fn(&str) -> String| {
            if let Some(m) = st.messages.first_mut().filter(|m| m.role == "system") {
                let text = m.content.as_ref().map(|c| c.to_text()).unwrap_or_default();
                m.content = Some(MessageContent::Text(f(&text)));
            }
        };
        if over(st) && !st.repo_map.is_empty() {
            let map = st.repo_map.clone();
            set_system(st, &|t| t.replace(&map, ""));
        }
        let mut sections: Vec<String> = st
            .project_memory
            .split("\n### ")
            .map(str::to_string)
            .collect();
        let mut current = st.project_memory.clone();
        while over(st) && sections.len() > 1 {
            sections.pop();
            let shrunk = sections.join("\n### ");
            let from = std::mem::replace(&mut current, shrunk.clone());
            set_system(st, &|t| t.replace(&from, &shrunk));
        }
        if over(st) {
            let excess_chars = (messages_tokens(&st.messages) + tools_tokens - ceiling) * 4;
            if let Some(m) = st.messages.iter_mut().rev().find(|m| m.role == "user") {
                let text = m.content.as_ref().map(|c| c.to_text()).unwrap_or_default();
                let keep = text
                    .chars()
                    .count()
                    .saturating_sub(excess_chars)
                    .max(MIN_USER_CHARS);
                m.content = Some(MessageContent::Text(truncate_middle(&text, keep)));
            }
        }
    }

    pub(crate) async fn fit_context(&self, st: &mut LoopState, iteration: usize) {
        // --- LOCAL FAST-PATH (TRANSITION TO KNOWLEDGE MODE) ---
        // If this is Turn 0 of a small model, and the user prompt DOES NOT look like
        st.turn_tools = st.tools.clone();
        // A conversational / knowledge-only turn (no action verbs like write,
        // run, fix, test…) should never be *forced* to call a tool — that is
        let last_user_prompt = st
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .and_then(|m| m.content.as_ref().map(|c| c.as_str()))
            .unwrap_or("");
        st.is_knowledge_only = !Self::looks_like_action_request(last_user_prompt);
        if st.is_knowledge_only && iteration == 0 {
            println!(
                "[AI] Knowledge-only query — keeping tools available but not forcing a tool call."
            );
        }

        // local backends: preflight trim so pasted specs + tool schemas fit
        // inside num_ctx. Without this, small local models get the full 24K+
        {
            use crate::domain::ai::context_budget::{self, ContextBudget};
            let out_reserve = st
                .req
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
                context_budget::estimate_tokens(
                    &serde_json::to_string(&st.tools).unwrap_or_default(),
                )
            };
            let mut report = context_budget::fit(&mut st.messages, tools_tokens, budget);
            if !report.fit {
                Self::shrink_prompt(st, tools_tokens, report.ceiling);
                report = context_budget::fit(&mut st.messages, tools_tokens, budget);
            }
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
                self.emit_event(
                    "ai-context-budget",
                    serde_json::to_value(&report).unwrap_or_default(),
                );
            }
        }
    }

    pub(crate) async fn build_system_blocks(&self, st: &mut LoopState, _iteration: usize) {
        // Transform messages to JSON format for the API request.
        //
        st.system_msg = {
            let joined = st
                .messages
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
                    if t.is_empty() {
                        continue;
                    }
                    if is_volatile(&t) {
                        volatile.push(t);
                    } else {
                        stable.push(t);
                    }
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
