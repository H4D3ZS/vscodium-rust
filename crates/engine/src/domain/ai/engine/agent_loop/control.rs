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

    pub(crate) async fn yolo_nudge(&self, st: &mut LoopState, iteration: usize) -> Result<Flow> {
                // Yolo mode: if no completion keyword declared and iterations remain, keep pushing.
                // Also reject completion if zero tools ran this turn (model trying to bail).
                // Cap consecutive YOLO nudges to prevent infinite spin.
                let yolo_upper = st.final_text.to_ascii_uppercase();
                let yolo_keyword = yolo_upper.contains("MISSION_ACCOMPLISHED")
                    || yolo_upper.contains("TASK_COMPLETE");
                let yolo_done = yolo_keyword && st.tools_run_this_turn > 0;
                if self.yolo_mode.load(Ordering::SeqCst)
                    && !yolo_done
                    && iteration < st.max_iterations - 1
                    && st.yolo_nudges < 10  // Max 10 consecutive YOLO nudges
                {
                    st.yolo_nudges += 1;
                    let reason = if yolo_keyword && st.tools_run_this_turn == 0 {
                        "you declared completion without running ANY tool — that is not acceptable. Do the work first."
                    } else {
                        "you have not completed the mission."
                    };
                    println!("[YOLO] {} Forcing continuation...", reason);
                    st.messages.push(ChatMessage {
                        role: "user".to_string(),
                        content: Some(MessageContent::Text(format!(
                            "YOLO MODE: {} Use tools NOW. Write code. Execute commands. Do not explain. \
                            Declare MISSION_ACCOMPLISHED only when all files are written and verified.",
                            reason
                        ))),
                        ..Default::default()
                    });
                    return Ok(Flow::Continue);
                }
        Ok(Flow::Next)
    }

    pub(crate) async fn stall_guard(&self, st: &mut LoopState) -> Result<Flow> {
                // Stall guard: a thinking model can spin for dozens of turns emitting
                // only reasoning (no content, no tools, no completion keyword). Detect
                // that and stop, returning the best answer captured so far, instead of
                // burning iterations until the ceiling.
                // A turn is a stall ONLY when there is genuinely nothing — no content,
                // no reasoning, and no tool calls. Reasoning-only turns are valid for
                // thinking models and should NOT count as stalls.
                let has_reasoning = !st.reasoning_buf.trim().is_empty();
                if st.final_text.trim().is_empty() && !has_reasoning && st.tools_run_this_turn == 0 {
                    st.empty_stall += 1;
                    if st.empty_stall >= 2 {
                        println!("[AI] Stall: {} empty/no-tool/no-reasoning turns — stopping.", st.empty_stall);
                        let out = if st.best_response.trim().is_empty() {
                            "The model produced no content or reasoning. Try a different model or simplify the prompt.".to_string()
                        } else {
                            std::mem::take(&mut st.best_response)
                        };
                        return Ok(Flow::Done(self.ground_final_answer(out, st.is_local_provider)));
                    }
                } else {
                    st.empty_stall = 0;
                }
        Ok(Flow::Next)
    }

    pub(crate) async fn no_tool_recovery(&self, st: &mut LoopState) -> Result<Flow> {
                // Non-native-tool recovery: the turn produced content but ZERO
                // executable tool calls (after native + MD-JSON + AutoApply
                // extraction). Models that accept the `tools` array but never emit
                // tool_calls (gemma-family fine-tunes, small locals) land here every
                // turn; the generic YOLO nudge can't fix them because they never saw
                // the text tool protocol. Recover deterministically:
                //   1. downgrade the run to the explicit text-JSON tool protocol,
                //   2. send a targeted corrective (cut-off / code-as-prose / no-op),
                //   3. after 3 consecutive no-tool turns, stop gracefully with the
                //      best answer instead of burning iterations.
                // (This branch only runs when the turn yielded zero tool calls.)
                // Trigger only on evidence of unfinished tool intent — a cut-off
                // stream, code emitted as prose, or yolo mode — so a legitimate
                // prose answer in agent mode still returns immediately below.
                let turn_is_agentic = !st.tools.is_empty() && !st.is_chat_mode
                    && (st.stream_stalled
                        || st.final_text.contains("```")
                        || self.yolo_mode.load(Ordering::SeqCst));
                if turn_is_agentic
                    && !st.final_text.trim().is_empty() && !st.final_text.contains("MISSION_ACCOMPLISHED") {
                        st.no_tool_content_turns += 1;
                        if !st.force_text_tool_protocol {
                            st.force_text_tool_protocol = true;
                            println!("[AI] Turn had content but no tool calls — downgrading to text-JSON tool protocol for the rest of this run.");
                        }
                        if st.no_tool_content_turns >= 3 {
                            println!("[AI] {} consecutive no-tool turns — model cannot drive the tool loop; stopping gracefully.", st.no_tool_content_turns);
                            let out = if st.best_response.trim().is_empty() {
                                st.final_text.to_string()
                            } else {
                                std::mem::take(&mut st.best_response)
                            };
                            return Ok(Flow::Done(self.ground_final_answer(out, st.is_local_provider)));
                        }
                        let corrective = if st.stream_stalled {
                            "Your previous reply was CUT OFF mid-stream and discarded — no file was written. \
                             Re-emit the COMPLETE work as ONE tool call, nothing else:\n\
                             ```json\n{\"name\": \"write_to_file\", \"arguments\": {\"path\": \"<file path>\", \"content\": \"<full file content>\"}}\n```"
                        } else if st.final_text.contains("```") {
                            "You wrote code as plain text — NOTHING was saved to disk. \
                             Re-emit it as ONE tool call, no prose before or after:\n\
                             ```json\n{\"name\": \"write_to_file\", \"arguments\": {\"path\": \"<file path>\", \"content\": \"<full file content>\"}}\n```"
                        } else {
                            "You produced no tool call, so nothing happened. Act NOW with ONE tool call in exactly this format:\n\
                             ```json\n{\"name\": \"tool_name\", \"arguments\": {\"arg\": \"value\"}}\n```"
                        };
                        st.messages.push(ChatMessage {
                            role: "user".to_string(),
                            content: Some(MessageContent::Text(corrective.to_string())),
                            ..Default::default()
                        });
                        return Ok(Flow::Continue);
                    }
        Ok(Flow::Next)
    }

    pub(crate) async fn nudge_or_finish(&self, st: &mut LoopState, iteration: usize) -> Result<Flow> {
                    let has_completion_keyword = st.raw_completion_keyword
                        && st.tools_run_this_turn > 0
                        && !st.bailed_without_action
                        && !st.verify_blocked_completion;
                    if st.raw_completion_keyword && st.tools_run_this_turn == 0 {
                        println!(
                            "[AI] Refusing premature completion in '{}' — zero tools ran since user message",
                            st.mode_str.as_str()
                        );
                    }
                    if st.raw_completion_keyword && st.bailed_without_action {
                        println!(
                            "[AI] Refusing premature completion in '{}' — user asked for action, model ran only recon (no write/run/patch)",
                            st.mode_str.as_str()
                        );
                    }

                    // Conversational / knowledge answer in Agent mode: if the
                    // user did NOT ask for an action (write/run/build/etc.) and
                    // the model produced a text answer with no tool calls this
                    // turn, surface it and STOP. Nudging an autonomous loop when
                    // there is nothing to execute just makes small local models
                    // ramble forever ("Agent executing…" with no reply) — which
                    // made the agent feel non-functional for plain questions.
                    if !st.prompt_demands_action
                        && st.tools_run_this_turn == 0
                        && !st.raw_completion_keyword
                        && !st.final_text.trim().is_empty()
                    {
                        println!("[AI] Agent mode: conversational answer, no action requested — returning text.");
                        return Ok(Flow::Break);
                    }

                    // Stuck-loop detection: if the model just hammered the
                    // same tool with the same arguments 3 times in a row, it's
                    // not making progress. Inject an "unstick" nudge.
                    let stuck = crate::agent_harness::detect_stuck_loop(&st.recent_tool_calls);

                    let base_nudge = Self::base_nudge(st.mode_str.as_str());

                    // When stuck: inject a synthetic ToolResult error for the repeated call
                    // before the nudge message.
                    if stuck {
                        Self::push_stuck_error(st, iteration);
                    }

                    let nudge_for_mode = Self::nudge_for(st, stuck, base_nudge);

                    if !has_completion_keyword && iteration < st.max_iterations - 1 {
                        println!(
                            "[AI] Persistent mode '{}' — continuing (iter {}/{}, tools_this_turn={}, stuck={})",
                            st.mode_str.as_str(), iteration, st.max_iterations, st.tools_run_this_turn, stuck
                        );
                        self.emit_event("ai-continuation", json!({
                            "iteration": iteration,
                            "max_iterations": st.max_iterations,
                            "mode": st.mode_str.as_str(),
                            "stuck": stuck,
                            "tools_this_turn": st.tools_run_this_turn,
                        }));
                        // Small models drift back to prose; re-show the exact
                        // single-format contract so the next turn is a tool call.
                        let nudge_text = if Self::is_small_model_name(&st.active_model) {
                            format!(
                                "{}\n\nYou replied with PROSE and no tool call. That is not allowed. \
                                 Emit the next step NOW as ONE fenced JSON block, nothing else:\n\
                                 ```json\n{{\"name\": \"view_file\", \"arguments\": {{\"path\": \"REPLACE\"}}}}\n```",
                                nudge_for_mode
                            )
                        } else {
                            nudge_for_mode.to_string()
                        };
                        st.messages.push(ChatMessage {
                            role: "user".to_string(),
                            content: Some(MessageContent::Text(nudge_text)),
                            ..Default::default()
                        });
                        // Clear stuck history after one nudge so the model gets
                        // a fair chance to break out.
                        if stuck { st.recent_tool_calls.clear(); }
                        return Ok(Flow::Continue);
                    }

                    self.announce_completion(st, has_completion_keyword);
        Ok(Flow::Next)
    }

    /// Fixed continuation prompt per mode.
    fn base_nudge(mode: &str) -> &'static str {
        match mode {
                        "BugBounty" | "Bug Bounty" => {
                            "Continue the bug-bounty mission. Call your next tool now \
                             (write_to_file for the PoC, run_command to execute it, view_file/grep \
                             for more recon). Do NOT respond with prose alone. Save artifacts to \
                             reports/ exploits/ payloads/ recon/. When every finding is on disk \
                             AND verified by run_command, declare MISSION_ACCOMPLISHED."
                        }
                        "Sentient" => {
                            "Continue. Execute the next step. Use tools. Do not describe — act. \
                             When fully done, declare MISSION_ACCOMPLISHED."
                        }
                        _ => {
                            "Keep going — you are in autonomous Agent mode (Cursor-style). \
                             Call the next tool now (view_file, grep, write_to_file, \
                             search_replace_edit, run_command). Do NOT pause for confirmation. \
                             If you are truly done, write 'TASK_COMPLETE' on its own line."
                        }
        }
    }

    /// Synthetic tool error that tells the model its repeated call is not working.
    fn push_stuck_error(st: &mut LoopState, iteration: usize) {
                        let repeated_tool = st.recent_tool_calls.last()
                            .and_then(|fp| fp.split("::").next())
                            .unwrap_or("unknown_tool")
                            .to_string();
                        st.messages.push(ChatMessage {
                            role: "tool".to_string(),
                            content: Some(MessageContent::Text(format!(
                                "ERROR: Tool '{}' returned the same result 3 times in a row. \
                                 This approach is not making progress. Do NOT call '{}' again with \
                                 the same arguments. Try a different tool or a different path.",
                                repeated_tool, repeated_tool
                            ))),
                            tool_call_id: Some(format!("stuck_guard_{}", iteration)),
                            ..Default::default()
                        });
    }

    /// Picks the corrective message for a text-only turn in persistent mode.
    fn nudge_for(st: &LoopState, stuck: bool, base_nudge: &'static str) -> &'static str {
                    if stuck {
                        // Concrete escape from a loop
                        "You are repeating the SAME tool call with the SAME arguments. STOP. \
                         Pick a different approach: try a different file, different search pattern, \
                         use write_to_file to create a missing file, or use run_command to gather \
                         new information. If you cannot make progress after one different attempt, \
                         write TASK_COMPLETE with a brief blocker explanation."
                    } else if st.raw_completion_keyword && st.tools_run_this_turn == 0 {
                        // Refuse premature stop
                        "You have not executed any tool yet for the user's current request. \
                         Do not stop. Begin work now: read the relevant files, then make the \
                         change with write_to_file or search_replace_edit, then verify with \
                         run_command. Only after work is on disk should you declare completion."
                    } else if st.raw_completion_keyword && st.bailed_without_action {
                        // User asked for action; model only did recon.
                        "STOP. You declared completion but you have only run RECON tools \
                         (grep / list_files / view_file / search_codebase). The user explicitly \
                         asked you to DO something (write/run/build/deploy/weaponize/...). \
                         You MUST now use an ACTION tool — `write_to_file`, `fast_apply`, \
                         `search_replace_edit`, or `run_command` — to actually perform the \
                         requested change. Tool errors are NOT a reason to stop: you are running \
                         on the user's real machine, not a sandbox. If `list_files` errors, try \
                         a different path. If a tool seems unavailable, call a different one. \
                         Only emit MISSION_ACCOMPLISHED after the requested work is on disk \
                         and verified."
                    } else {
                        base_nudge
                    }
    }

    fn announce_completion(&self, st: &LoopState, has_completion_keyword: bool) {
                    println!("[AI] Persistent mode '{}' — completion signaled or iteration limit reached.", st.mode_str.as_str());
                    if has_completion_keyword {
                        self.emit_event("ai-mission-complete", json!({
                            "mode": st.mode_str.as_str(),
                            "tools_run": st.tools_run_this_turn,
                            "action_tools_run": st.action_tools_run_this_turn,
                        }));
                        self.emit_event("app-toast", json!({
                            "message": format!("{} mission complete — review reports/ and chat", st.mode_str.as_str()),
                            "type": "success",
                        }));
                    }
    }

    pub(crate) async fn text_turn_policy(&self, st: &mut LoopState, iteration: usize) -> Result<Flow> {
                // Planning mode: emit checkpoint and STOP — let the user decide next step.
                // (Previously this auto-pushed to execution, which caused unsolicited tool calls.)
                if st.req.mode.as_deref() == Some("Planning") {
                    println!("[AI] Planning response received — stopping loop. User must approve next step.");
                    self.emit_event("ai-checkpoint", json!({
                        "id": uuid::Uuid::new_v4().to_string(),
                        "message": "Plan ready. Send 'execute' or switch to Execution mode to proceed.",
                        "open_file": "task.md"
                    }));
                    return Ok(Flow::Break); // Return plan to user — do not auto-execute
                } else if iteration == 0 && st.turn_tools.is_empty() && st.is_small_model {
                    // KNOWLEDGE RETURN: Small models often ramble or hallucinate when they have 
                    // a multi-turn history with no tools. If Turn 0 answered the question 
                    // from memory, return now to keep latency sub-second and avoid Turn 1 timeout.
                    println!("[AI] Knowledge turn complete. Returning results from memory.");
                    return Ok(Flow::Break);
                } else if st.is_persistent_mode {

                    // Cursor-style autonomous continuation. The model returned a
                    // text-only message; we treat this as "the model paused" and
                    // nudge it to keep executing UNLESS it signaled completion.
                    //
                    // Only structured tokens count as completion signals. Earlier
                    // versions also matched casual phrases like "READY FOR REVIEW",
                    // "ALL DONE", "FULLY COMPLETE", and "EVERYTHING IS DONE" — but
                    // those phrases appear naturally in audit/review responses
                    // ("findings ready for review", "the refactor is fully
                    // complete") and were terminating the loop after only 4 tool
                    // calls on multi-step missions. The model now has to emit
                    // the explicit token `MISSION_ACCOMPLISHED` or `TASK_COMPLETE`
                    // (with the underscore) to stop the loop.
                    let upper = st.final_text.to_ascii_uppercase();

                    // Plan-mode pause: model output AWAITING_APPROVAL → pause loop until
                    // the frontend sends [PROCEED] (which calls resume_ai_agent).
                    sub!(self.await_plan_approval(st, iteration).await?);

                    st.raw_completion_keyword = upper.contains("MISSION_ACCOMPLISHED")
                        || upper.contains("TASK_COMPLETE");

                    // Premature-completion guard: if the model wants to bail
                    // before running ANY tool this turn, refuse — that's a
                    // small model giving up instead of working.
                    //
                    // Action-tool guard: if the user prompt demands action
                    // (write/run/build/deploy/weaponize/...) and the model
                    // only ran recon tools (grep, list_files, view_file),
                    // refuse completion. Recon alone never satisfies a
                    // "weaponize this .env" mission.
                    st.bailed_without_action =
                        st.prompt_demands_action && st.action_tools_run_this_turn == 0;

                    // ── Act → Verify → self-fix gate ─────────────────────────────────
                    // Before honoring a completion keyword, if the executor edited code this
                    // run, run the existing verify tool. Block completion while the build /
                    // types are broken and feed the errors back so the model fixes them
                    // (Cursor-style). Verify only runs at completion attempts, so the loop
                    // pays the cargo-check cost a few times at most, not on every step.
                    sub!(self.verify_gate(st, iteration).await?);
                    sub!(self.nudge_or_finish(st, iteration).await?);
                }
        Ok(Flow::Next)
    }

}
