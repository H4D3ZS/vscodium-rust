use super::{Flow, LoopState, YoloGuard};
use crate::domain::ai::engine::guards::*;
use crate::domain::ai::engine::sentient::Sentient;
use crate::domain::ai::engine::types::*;
use anyhow::Result;
use std::sync::atomic::Ordering;

impl Sentient {
    pub(crate) async fn phase_wrap(&self, st: &mut LoopState, iteration: usize) {
        // PHASE-WRAP: compress context → .aim every N iterations, keeping context window tiny.
        // This is the "1 gist token" mechanism: AI never goes dumb because .aim IS the brain,
        // the context window is just a scratchpad that gets wiped and refilled from .aim.
        if iteration > 0 && iteration % (st.phase_wrap_every as usize) == 0 {
            self.auto_phase_wrap(&mut st.messages, iteration as u32, &st.phase_files_written)
                .await;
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
                self.auto_phase_wrap(&mut st.messages, iteration as u32, &st.phase_files_written)
                    .await;
                st.phase_files_written.clear();
            }
        }
    }

    pub(crate) async fn begin_step(&self, _st: &mut LoopState, iteration: usize) -> Result<Flow> {
        // Update TaskPlanner state: we are now executing the current iteration
        self.task_planner
            .transition_to(crate::task_planner::TaskState::Executing(iteration))
            .await;
        self.emit_event(
            "ai-task-plan-updated",
            self.task_planner.current_task_metadata().await,
        );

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
        const REFLECT_EVERY: usize = 5;
        if st.is_persistent_mode && iteration > 0 && iteration % REFLECT_EVERY == 0 {
            if !self.task_planner.get_steps().await.is_empty() {
                let _ = self.task_planner.advance_step().await;
                self.emit_event(
                    "ai-task-plan-updated",
                    self.task_planner.current_task_metadata().await,
                );
            }
            st.messages.retain(|m| {
                !(m.role == "system"
                    && m.content
                        .as_ref()
                        .map(|c| c.as_str().contains("[REFLECTION CHECKPOINT]"))
                        .unwrap_or(false))
            });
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
        {
            // Small model plan injection: keep the model oriented by
            // injecting a one-line status after each tool result.
            if st.is_small_model && iteration > 0 {
                let already_has_plan = st.messages.iter().any(|m| {
                    m.role == "system"
                        && m.content
                            .as_ref()
                            .map(|c| c.as_str().contains("[PLAN]"))
                            .unwrap_or(false)
                });
                if !already_has_plan {
                    let last_tool_desc = st
                        .messages
                        .iter()
                        .rev()
                        .find(|m| m.role == "tool")
                        .and_then(|m| {
                            m.content.as_ref().map(|c| {
                                let t = c.to_text();
                                let first = t.lines().next().unwrap_or("");
                                if first.len() > 80 {
                                    truncate_bytes(first, 80).to_string()
                                } else {
                                    first.to_string()
                                }
                            })
                        })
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
                let (_, failure_summary) =
                    crate::agent_harness::check_verification_failure(&st.messages);
                st.messages.retain(|m| {
                    !(m.role == "system"
                        && m.content
                            .as_ref()
                            .map(|c| c.as_str().contains("[VERIFICATION FAILURE]"))
                            .unwrap_or(false))
                });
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
                let thinking_prompt =
                    crate::agent_harness::phase_thinking_prompt(iteration, has_failures);
                if !thinking_prompt.is_empty() {
                    st.messages.retain(|m| {
                        !(m.role == "system"
                            && m.content
                                .as_ref()
                                .map(|c| c.as_str().contains("[PHASE THINKING]"))
                                .unwrap_or(false))
                    });
                    st.messages.push(ChatMessage {
                        role: "system".to_string(),
                        content: Some(MessageContent::Text(format!(
                            "[PHASE THINKING]\n{}",
                            thinking_prompt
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
                st.messages.retain(|m| {
                    !(m.role == "system"
                        && m.content
                            .as_ref()
                            .map(|c| c.as_str().contains("[TASK PROGRESS]"))
                            .unwrap_or(false))
                });
                st.messages.push(ChatMessage {
                    role: "system".to_string(),
                    content: Some(MessageContent::Text(nudge.to_string())),
                    ..Default::default()
                });
            }
        }

        // Cursor-style zero-grep: re-inject enforcement each run when AIM is warm.
        if st.aim_indexed_files > 0 && iteration <= 4 {
            st.messages.retain(|m| {
                !(m.role == "system"
                    && m.content
                        .as_ref()
                        .map(|c| c.as_str().contains("[ZERO-GREP ENFORCED]"))
                        .unwrap_or(false))
            });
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
            st.messages.retain(|m| {
                !(m.role == "system"
                    && m.content
                        .as_ref()
                        .map(|c| c.as_str().contains("[PLAN PHASE"))
                        .unwrap_or(false))
            });
        }

        crate::agent_harness::apply_tool_result_budget(
            &mut st.messages,
            crate::agent_harness::DEFAULT_TOOL_RESULT_CHAR_BUDGET,
        );
    }

    pub(crate) async fn plan_run(&self, st: &mut LoopState) {
        st.mode_str = st.req.mode.as_deref().unwrap_or("Agent").to_string();
        st.is_offensive_engagement =
            Self::is_offensive_engagement(st.mode_str.as_str(), &st.last_user_text);
        st.is_chat_mode = st.mode_str.as_str() == "Chat" || st.mode_str.as_str() == "Ask";
        // Modes that should run autonomously until the model signals done.
        // Agent + BugBounty are Cursor-style action modes; Sentient is the
        st.is_persistent_mode = matches!(
            st.mode_str.as_str(),
            "Agent"
                | "Harness"
                | "Execution"
                | "BugBounty"
                | "Bug Bounty"
                | "RedTeam"
                | "Red Team"
                | "Fast"
                | "Sentient"
                | "Autonomous"
                | "Security"
                | "Plan"
                | "Verify"
                | "Planning"
        );

        // Cursor-style autonomy: in persistent action modes, the user already
        // opted in by picking the mode. Auto-enable YOLO for the duration of
        let yolo_already_on = self.yolo_mode.load(Ordering::SeqCst);
        let auto_yolo =
            st.is_persistent_mode && !st.is_chat_mode && self.tool_invoker.policy.auto_mode();
        if auto_yolo && !yolo_already_on {
            self.set_yolo_mode(true);
            st.yolo_guard = Some(YoloGuard(self.yolo_mode.clone()));
            println!(
                "[AI] Auto-enabled YOLO for persistent mode '{}'",
                st.mode_str.as_str()
            );
        }
        let yolo_start = self.yolo_mode.load(Ordering::SeqCst);

        st.max_iterations = if st.is_chat_mode {
            1 // Chat mode — single turn, no autonomous looping
        } else if st.mode_str.as_str() == "Subagent" {
            // Nested `task`-tool loop — kept tight so a sub-agent can't burn the
            // parent's budget. Checked before `yolo_start` so an outer YOLO run
            // can't lift the cap. Plan §3.2.
            std::env::var("KORTEX_SUBAGENT_MAX_ITERS")
                .ok()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .filter(|n| *n > 0)
                .unwrap_or(15)
        } else if st.mode_str.as_str() == "Harness" {
            200
        } else if yolo_start {
            200 // Full autonomy — run until completion keyword
        } else if st.mode_str.as_str() == "Sentient" || st.mode_str.as_str() == "Autonomous" {
            150
        } else if st.mode_str.as_str() == "Security"
            || st.mode_str.as_str() == "BugBounty"
            || st.mode_str.as_str() == "Bug Bounty"
        {
            150
        } else if st.is_persistent_mode {
            // Agent / Fast / Execution / Plan / Verify — Cursor-style
            150
        } else {
            50
        };

        // Token / cost / wall-clock ceilings for this run; YOLO does not lift them.
        st.budget =
            super::budget::RunBudget::new(self.tool_invoker.policy.limits(), st.is_local_provider);
        if st.mode_str.as_str() != "Subagent" {
            self.tool_invoker.policy.reset_run();
        }
    }

    pub(crate) async fn detect_intent(&self, st: &mut LoopState) {
        // Detect "action intent" in the user's last user-role message so we
        // know whether to apply the action-tool gate. Recon-only prompts
        // ("audit this", "review my code") are exempt.
        st.last_user_text = st
            .req
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .and_then(|m| m.content.as_ref())
            .map(|c| c.as_str().to_ascii_lowercase())
            .unwrap_or_default();
        // Whether this turn needs autonomous tool use (ACTION) vs a plain answer
        // (CHAT). We do NOT rely on a hardcoded verb list to decide — that never
        st.prompt_demands_action = {
            const ACTION_VERB_HINTS: &[&str] = &[
                "write",
                "create",
                "generate",
                "make",
                "build",
                "implement",
                "add",
                "edit",
                "patch",
                "fix",
                "refactor",
                "delete",
                "remove",
                "run",
                "execute",
                "launch",
                "deploy",
                "install",
                "compile",
                "weaponize",
                "weaponise",
                "exploit",
                "poc",
                "attack",
                "fuzz",
                "scan",
                "audit",
                "analyze",
                "analyse",
                "inspect",
                "assess",
                "review",
                "inject",
                "craft",
                "emit",
                "spawn",
                "bruteforce",
                "crack",
                "save",
                "persist",
                "store",
                "push",
                "commit",
                "merge",
                "pentest",
                "penetration",
                "recon",
                "reconnaissance",
                "enumerate",
                "hunt",
                "probe",
                "harden",
                "discover",
                "intercept",
                "sniff",
                "reverse",
                "decompile",
                "disassemble",
            ];
            let mode_l = st.req.mode.as_deref().unwrap_or("").to_ascii_lowercase();
            let sec_mode = Self::is_offensive_engagement(&mode_l, &st.last_user_text);
            let intent_tag = st.last_user_text.contains("[intent:");
            let verb_hint = ACTION_VERB_HINTS
                .iter()
                .any(|v| st.last_user_text.contains(v));
            if sec_mode || intent_tag || verb_hint {
                true
            } else {
                // Ambiguous to the heuristic — let the model decide. Falls back to
                // CHAT only if the classification call itself fails.
                self.classify_action_intent(&st.req, &st.last_user_text)
                    .await
                    .unwrap_or(false)
            }
        };
    }

    pub(crate) async fn init_run_state(&self, st: &mut LoopState) {
        // 5. Final Initialization
        self.memory_store.store_conversation(&st.messages).await;

        // Load available tools dynamically (already includes offensive tools from AiTools)
        // Consistently use the tools variable defined at the top of the function

        // Reset stop signal before starting loop
        self.reset_stop_signal();

        // Cursor-style autonomy guards:
        //  - recent_tool_calls: detect when the model is stuck repeating the
        st.recent_tool_calls = Vec::with_capacity(8);
        st.tools_run_this_turn = 0;
        // Non-native-tool recovery state (persists for the whole run):
        //  - no_tool_content_turns: consecutive agent-mode turns that produced
        st.no_tool_content_turns = 0;
        st.force_text_tool_protocol = false;
        // Action tools = anything that writes to disk or executes commands
        // (as opposed to pure recon: view_file / grep / list_files /
        st.action_tools_run_this_turn = 0;
        // Act → Verify → self-fix gate state (persists across iterations for the whole run).
        // When the executor edits code, the model may not declare completion until a verify
        // (cargo check / npm typecheck) passes; failures are fed back so it self-corrects.
        st.unverified_edits = false; // a code file was edited but not yet verified clean
        st.any_rust_edit = false; // -> verify with `cargo check` (else `npm run typecheck`)
        st.verify_fix_attempts = 0;
    }

    pub(crate) async fn init_counters(&self, st: &mut LoopState) {
        // Phase-Wrap tracking: files written in the current context window
        st.phase_files_written = Vec::new();
        // Run-level accumulator (never cleared on phase-wrap) — powers the
        // Antigravity-style "N files changed" summary emitted at completion.
        st.run_files_written = Vec::new();
        // Best non-empty assistant text seen this run (incl. promoted reasoning from
        // thinking models). Returned if the loop ends with empty final text — e.g. a
        st.best_response = String::new();
        // Stall guard counter: tracks consecutive empty/no-tool turns
        st.empty_stall = 0;
        // YOLO mode: count consecutive nudges to prevent infinite spin
        st.yolo_nudges = 0;
        // Trigger Phase-Wrap every N iterations to compress context → .aim.
        // Local/local models have small context windows — wrap aggressively to prevent truncation.
        st.phase_wrap_every = {
            let m = st.req.model.to_lowercase();
            if st.req.mode.as_deref() == Some("Harness") {
                1
            } else if st.is_local_provider {
                if Self::is_small_model_name(&m) {
                    12
                } else {
                    18
                }
            } else if Self::is_small_model_name(&m) {
                12
            } else {
                24
            }
        };
    }
}
