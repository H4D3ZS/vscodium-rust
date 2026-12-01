use super::{sub, Flow, LoopState, MAX_NUDGES};
use crate::domain::ai::engine::sentient::Sentient;
use crate::domain::ai::engine::types::*;
use anyhow::Result;
use serde_json::json;
use std::sync::atomic::Ordering;

impl Sentient {

    pub(crate) async fn yolo_nudge(&self, st: &mut LoopState, iteration: usize) -> Result<Flow> {
                // Yolo mode: if no completion keyword declared and iterations remain, keep pushing.
                // Also reject completion if zero tools ran this turn (model trying to bail).
                // Cap consecutive YOLO nudges to prevent infinite spin.
                let yolo_upper = st.final_text.to_ascii_uppercase();
                let yolo_keyword = yolo_upper.contains("MISSION_ACCOMPLISHED")
                    || yolo_upper.contains("TASK_COMPLETE");
                let yolo_done = st.tools_run_this_turn > 0;
                if self.yolo_mode.load(Ordering::SeqCst)
                    && !yolo_done
                    && iteration < st.max_iterations - 1
                    && st.yolo_nudges < MAX_NUDGES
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
                let turn_is_agentic = !st.tools.is_empty() && !st.is_chat_mode && st.tools_run_this_turn == 0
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

    /// Text-only turn in a persistent mode. Once tools have run, a final answer
    /// is the completion; before that the model gets a few bounded nudges.
    pub(crate) async fn nudge_or_finish(&self, st: &mut LoopState, iteration: usize) -> Result<Flow> {
        let tools_ran = st.tools_run_this_turn > 0;
        // A plain question gets a plain answer.
        if !st.prompt_demands_action && !tools_ran && !st.raw_completion_keyword && !st.final_text.trim().is_empty() {
            return self.finalize_answer(st).await;
        }
        let blocked = st.verify_blocked_completion;
        let room = iteration + 1 < st.max_iterations;
        if !room || !(blocked || (!tools_ran && st.yolo_nudges < MAX_NUDGES)) {
            self.announce_completion(st, tools_ran && !blocked);
            return Ok(Flow::Next);
        }
        if !blocked {
            st.yolo_nudges += 1;
        }
        self.emit_event("ai-continuation", json!({
            "iteration": iteration,
            "max_iterations": st.max_iterations,
            "mode": st.mode_str.as_str(),
            "tools_this_turn": st.tools_run_this_turn,
        }));
        let nudge = if st.raw_completion_keyword && !tools_ran {
            "You have not executed any tool yet for the user's current request. Do not stop. \
             Begin work now: read the relevant files, then make the change with write_to_file \
             or search_replace_edit, then verify with run_command."
        } else {
            Self::base_nudge(st.mode_str.as_str())
        };
        // Small models drift back to prose; re-show the exact single-format contract.
        let text = if Self::is_small_model_name(&st.active_model) {
            format!(
                "{nudge}\n\nYou replied with PROSE and no tool call. That is not allowed. \
                 Emit the next step NOW as ONE fenced JSON block, nothing else:\n\
                 ```json\n{{\"name\": \"view_file\", \"arguments\": {{\"path\": \"REPLACE\"}}}}\n```"
            )
        } else {
            nudge.to_string()
        };
        st.messages.push(ChatMessage {
            role: "user".to_string(),
            content: Some(MessageContent::Text(text)),
            ..Default::default()
        });
        Ok(Flow::Continue)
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

    fn announce_completion(&self, st: &LoopState, completed: bool) {
        println!("[AI] Persistent mode '{}' — completed.", st.mode_str.as_str());
        if completed {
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
                    return self.finalize_answer(st).await;
                } else if iteration == 0 && st.turn_tools.is_empty() && st.is_small_model {
                    // KNOWLEDGE RETURN: Small models often ramble or hallucinate when they have 
                    // a multi-turn history with no tools. If Turn 0 answered the question 
                    // from memory, return now to keep latency sub-second and avoid Turn 1 timeout.
                    println!("[AI] Knowledge turn complete. Returning results from memory.");
                    return self.finalize_answer(st).await;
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
