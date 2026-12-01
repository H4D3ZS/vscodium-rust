use super::{sub, Flow, LoopState};
use crate::domain::ai::engine::autonomous::*;
use crate::domain::ai::engine::sentient::{Sentient, LOCAL_ESSENTIAL_TOOLS};
use crate::domain::ai::engine::types::*;
use anyhow::{anyhow, Result};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl Sentient {
    pub(crate) async fn phase_wrap(&self, st: &mut LoopState, iteration: usize) {
            // PHASE-WRAP: compress context → .aim every N iterations, keeping context window tiny.
            // This is the "1 gist token" mechanism: AI never goes dumb because .aim IS the brain,
            // the context window is just a scratchpad that gets wiped and refilled from .aim.
            if iteration > 0 && iteration % (st.phase_wrap_every as usize) == 0 {
                self.auto_phase_wrap(&mut st.messages, iteration as u32, &st.phase_files_written).await;
                st.phase_files_written.clear();
            }

            // Emergency context overflow guard: catches intra-phase bloat that slips
            // between scheduled phase-wraps. Small local models (8K ctx) can overflow
            // within a single 12-iteration phase if tool results are large.
            {
                let estimated = Self::estimate_messages_tokens(&st.messages);
                let limit = Self::model_context_limit(&st.req.model);
                if iteration > 0 && estimated > limit * 85 / 100 {
                    println!("[AI] Context guard: ~{} tokens exceeds 85% of {} limit. Forcing early phase-wrap.",
                        estimated, limit);
                    self.auto_phase_wrap(&mut st.messages, iteration as u32, &st.phase_files_written).await;
                    st.phase_files_written.clear();
                }
            }
    }

    pub(crate) async fn begin_step(&self, st: &mut LoopState, iteration: usize) -> Result<Flow> {
            // Update TaskPlanner state: we are now executing the current iteration
            self.task_planner.transition_to(crate::task_planner::TaskState::Executing(iteration)).await;
            self.emit_event("ai-task-plan-updated", self.task_planner.current_task_metadata().await);

            // HADES SYNERGY: Orchestrate the mission step via the specialized harness
            if let Some(harness) = self.get_hades_harness() {
                let _ = harness.execute_agent_step(&format!("Iteration {}", iteration)).await;
            }

            if self.is_stopped() {
                println!(
                    "[AI] Loop interrupted by stop signal at iteration {}",
                    iteration
                );
                return Ok(Flow::Done("Execution stopped by user.".to_string()));
            }

        Ok(Flow::Next)
    }

    pub(crate) async fn reflection_checkpoint(&self, st: &mut LoopState, iteration: usize) {
            // ── Reflection checkpoint (long-horizon coherence + live plan progress) ──
            // Every few iterations in a persistent run, step the plan forward in the UI
            // and inject a brief reflection so the model re-grounds against its plan
            // instead of drifting. Only the latest reflection is kept (old ones are
            // stripped) so context stays bounded; this adds context to the next model
            // call rather than spending an extra round-trip.
            const REFLECT_EVERY: usize = 5;
            if st.is_persistent_mode && iteration > 0 && iteration % REFLECT_EVERY == 0 {
                if !self.task_planner.get_steps().await.is_empty() {
                    let _ = self.task_planner.advance_step().await;
                    self.emit_event("ai-task-plan-updated", self.task_planner.current_task_metadata().await);
                }
                st.messages.retain(|m| !(m.role == "system"
                    && m.content.as_ref().map(|c| c.as_str().contains("[REFLECTION CHECKPOINT]")).unwrap_or(false)));
                st.messages.push(ChatMessage {
                    role: "system".to_string(),
                    content: Some(MessageContent::Text(
                        "### [REFLECTION CHECKPOINT]\nBefore your next action, reason briefly: \
                         (1) which plan steps are DONE and which remain? (2) is your current approach \
                         working, or are you looping/stuck? (3) what is the single most important next \
                         action? If an approach has failed twice, change strategy now. Then continue \
                         executing — do not stop to ask.".to_string(),
                    )),
                    ..Default::default()
                });
            }

    }

    pub(crate) async fn fable_prompts(&self, st: &mut LoopState, iteration: usize) {
            // ── Fable-5 Critical Thinking: phase-specific reasoning prompts ──
            // Injects context-aware thinking prompts based on iteration count and
            // whether recent actions failed. This is the core Fable-5 pattern:
            // the model MUST reason before acting, not just act.
            {
                // Small model plan injection: keep the model oriented by
                // injecting a one-line status after each tool result.
                if st.is_small_model && iteration > 0 {
                    let already_has_plan = st.messages.iter().any(|m| {
                        m.role == "system" && m.content.as_ref().map(|c| c.as_str().contains("[PLAN]")).unwrap_or(false)
                    });
                    if !already_has_plan {
                        let last_tool_desc = st.messages.iter().rev()
                            .find(|m| m.role == "tool")
                            .and_then(|m| m.content.as_ref().map(|c| {
                                let t = c.to_text();
                                let first = t.lines().next().unwrap_or("");
                                if first.len() > 80 { truncate_bytes(first, 80).to_string() } else { first.to_string() }
                            }))
                            .unwrap_or_else(|| "(no result)".to_string());
                        st.messages.push(ChatMessage {
                            role: "system".to_string(),
                            content: Some(MessageContent::Text(format!(
                                "[PLAN] iter {}: Last: {}… Continue until MISSION_ACCOMPLISHED.",
                                iteration, last_tool_desc
                            ))),
                            tool_calls: None,
                            tool_call_id: None,
                            metadata: None,
                        });
                    }
                }

                let has_failures = {
                    let (fail, _) = crate::agent_harness::check_verification_failure(&st.messages);
                    fail
                };

                // Check for verification failures → inject recovery prompt
                if has_failures && iteration > 0 {
                    let (_, failure_summary) = crate::agent_harness::check_verification_failure(&st.messages);
                    st.messages.retain(|m| !(m.role == "system"
                        && m.content.as_ref().map(|c| c.as_str().contains("[VERIFICATION FAILURE]")).unwrap_or(false)));
                    st.messages.push(ChatMessage {
                        role: "system".to_string(),
                        content: Some(MessageContent::Text(format!(
                            "### [VERIFICATION FAILURE]\nThe last action produced errors:\n{}\n\
                             Do NOT declare success. Fix the error first:\n\
                             1. Read the error message carefully — what exactly failed?\n\
                             2. View the relevant file(s) to understand the current state\n\
                             3. Apply a targeted fix (surgical edit, not full rewrite)\n\
                             4. Re-run verification to confirm the fix works\n\
                             Think in `<think>` about the root cause before acting.",
                            failure_summary
                        ))),
                        ..Default::default()
                    });
                }

                // Phase-specific thinking prompts (Fable-5 pattern)
                if !st.is_chat_mode {
                    let thinking_prompt = crate::agent_harness::phase_thinking_prompt(iteration, has_failures);
                    if !thinking_prompt.is_empty() {
                        st.messages.retain(|m| !(m.role == "system"
                            && m.content.as_ref().map(|c| c.as_str().contains("[PHASE THINKING]")).unwrap_or(false)));
                        st.messages.push(ChatMessage {
                            role: "system".to_string(),
                            content: Some(MessageContent::Text(format!(
                                "[PHASE THINKING]\n{}", thinking_prompt
                            ))),
                            ..Default::default()
                        });
                    }
                }
            }

    }

    pub(crate) async fn tool_nudges(&self, st: &mut LoopState, iteration: usize) {
            if st.is_persistent_mode {
                if let Some(nudge) = crate::agent_harness::todo_nudge(iteration) {
                    st.messages.retain(|m| !(m.role == "system"
                        && m.content.as_ref().map(|c| c.as_str().contains("[TASK PROGRESS]")).unwrap_or(false)));
                    st.messages.push(ChatMessage {
                        role: "system".to_string(),
                        content: Some(MessageContent::Text(nudge.to_string())),
                        ..Default::default()
                    });
                }
            }

            // Cursor-style zero-grep: re-inject enforcement each run when AIM is warm.
            if st.aim_indexed_files > 0 && iteration <= 4 {
                st.messages.retain(|m| !(m.role == "system"
                    && m.content.as_ref().map(|c| c.as_str().contains("[ZERO-GREP ENFORCED]")).unwrap_or(false)));
                st.messages.push(ChatMessage {
                    role: "system".to_string(),
                    content: Some(MessageContent::Text(format!(
                        "### [ZERO-GREP ENFORCED] AIM index active ({})\n\
                         ### BRAIN already contains the project tree — do NOT re-discover it.\n\
                         **Blocked (orientation only):**root `list_files`, `list_dir_tree`, shell `ls`/`dir`/`find`/`tree`, \
                         broad grep (TODO/FIXME/import/.*), repo-wide `**/*` globs.\n\
                         **Still allowed — use freely when needed:**targeted `grep` (specific symbol/string), \
                         scoped `glob` (e.g. `backend/**/*.py`), `search_codebase`, `semantic_search`, \
                         `view_file`, `run_command` for build/test/git.",
                        crate::domain::ai::engine::prefix_cache::indexed_hint(st.aim_indexed_files)
                    ))),
                    ..Default::default()
                });
            }

    }

    pub(crate) async fn prepare_messages(&self, st: &mut LoopState, iteration: usize) {
            self.wait_if_paused().await; // Wait here if user paused before starting next loop

            // Leaving the planner's PLAN phase: drop the "don't edit" directive so the
            // executor model (iter 1+) is free to write code and run commands.
            if iteration > 0 {
                st.messages.retain(|m| !(m.role == "system"
                    && m.content.as_ref().map(|c| c.as_str().contains("[PLAN PHASE")).unwrap_or(false)));
            }

            crate::agent_harness::apply_tool_result_budget(
                &mut st.messages,
                crate::agent_harness::DEFAULT_TOOL_RESULT_CHAR_BUDGET,
            );

    }
}
