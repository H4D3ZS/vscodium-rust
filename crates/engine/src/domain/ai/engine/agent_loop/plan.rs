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
    pub(crate) async fn plan_run(&self, st: &mut LoopState) {
        st.mode_str = st.req.mode.as_deref().unwrap_or("Agent").to_string();
        st.is_offensive_engagement =
            Self::is_offensive_engagement(st.mode_str.as_str(), &st.last_user_text);
        st.is_chat_mode = st.mode_str.as_str() == "Chat" || st.mode_str.as_str() == "Ask";
        // Modes that should run autonomously until the model signals done.
        // Agent + BugBounty are Cursor-style action modes; Sentient is the
        // strongest. Treat all three as persistent loops with high caps so
        // the agent doesn't stop after the first text response from a small
        // model that drifted into prose for one turn.
        st.is_persistent_mode = matches!(
            st.mode_str.as_str(),
            "Agent" | "Harness" | "Execution" | "BugBounty" | "Bug Bounty"
                | "RedTeam" | "Red Team" | "Fast" | "Sentient" | "Autonomous"
                | "Security" | "Plan" | "Verify" | "Planning"
        );

        // Cursor-style autonomy: in persistent action modes, the user already
        // opted in by picking the mode. Auto-enable YOLO for the duration of
        // this call so notify_user blocks, permission-gated tools, and
        // pre-verification all behave like a real autonomous agent.
        let yolo_already_on = self.yolo_mode.load(Ordering::SeqCst);
        let auto_yolo = st.is_persistent_mode && !st.is_chat_mode;
        if auto_yolo && !yolo_already_on {
            self.set_yolo_mode(true);
            println!("[AI] Auto-enabled YOLO for persistent mode '{}'", st.mode_str.as_str());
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
        } else if st.mode_str.as_str() == "Security" || st.mode_str.as_str() == "BugBounty" || st.mode_str.as_str() == "Bug Bounty" {
            150
        } else if st.is_persistent_mode {
            // Agent / Fast / Execution / Plan / Verify — Cursor-style
            150
        } else {
            50
        };

    }

    pub(crate) async fn detect_intent(&self, st: &mut LoopState) {
        // Detect "action intent" in the user's last user-role message so we
        // know whether to apply the action-tool gate. Recon-only prompts
        // ("audit this", "review my code") are exempt.
        st.last_user_text = st.req.messages.iter().rev()
            .find(|m| m.role == "user")
            .and_then(|m| m.content.as_ref())
            .map(|c| c.as_str().to_ascii_lowercase())
            .unwrap_or_default();
        // Whether this turn needs autonomous tool use (ACTION) vs a plain answer
        // (CHAT). We do NOT rely on a hardcoded verb list to decide — that never
        // generalizes across the many local + cloud models this IDE runs. Instead:
        //   1. Explicit USER signals win instantly (no model call): an offensive
        //      MODE (Bug Bounty / Red Team) or an injected `[INTENT: …]` selector.
        //   2. A cheap verb hint catches the obvious "write/fix/scan/exploit…" cases
        //      with zero latency.
        //   3. For everything the hint thinks is "chat", we ASK THE MODEL ITSELF
        //      (classify_action_intent) — so phrasings with no known verb
        //      ("do comprehensive penetration testing", "look into why X breaks")
        //      are understood by intelligence, not regex. The hint is only a
        //      fast-positive + offline fallback if the model call fails.
        st.prompt_demands_action = {
            const ACTION_VERB_HINTS: &[&str] = &[
                "write", "create", "generate", "make", "build", "implement",
                "add", "edit", "patch", "fix", "refactor", "delete", "remove",
                "run", "execute", "launch", "deploy", "install", "compile",
                "weaponize", "weaponise", "exploit", "poc", "attack", "fuzz", "scan",
                "audit", "analyze", "analyse", "inspect", "assess", "review",
                "inject", "craft", "emit", "spawn", "bruteforce", "crack",
                "save", "persist", "store", "push", "commit", "merge",
                "pentest", "penetration", "recon", "reconnaissance", "enumerate",
                "hunt", "probe", "harden", "discover", "intercept", "sniff",
                "reverse", "decompile", "disassemble",
            ];
            let mode_l = st.req.mode.as_deref().unwrap_or("").to_ascii_lowercase();
            let sec_mode = Self::is_offensive_engagement(&mode_l, &st.last_user_text);
            let intent_tag = st.last_user_text.contains("[intent:");
            let verb_hint = ACTION_VERB_HINTS.iter().any(|v| st.last_user_text.contains(v));
            if sec_mode || intent_tag || verb_hint {
                true
            } else {
                // Ambiguous to the heuristic — let the model decide. Falls back to
                // CHAT only if the classification call itself fails.
                self.classify_action_intent(&st.req, &st.last_user_text).await.unwrap_or(false)
            }
        };

    }

    pub(crate) async fn init_run_state(&self, st: &mut LoopState) {
        // 5. Final Initialization
        self.memory_store.store_conversation(&st.messages).await;
        let _task_meta = self.task_planner.current_task_metadata().await;

        // Load available tools dynamically (already includes offensive tools from AiTools)
        // Consistently use the tools variable defined at the top of the function

        // Reset stop signal before starting loop
        self.reset_stop_signal();

        // Cursor-style autonomy guards:
        //  - recent_tool_calls: detect when the model is stuck repeating the
        //    same tool with the same arguments. Triggers a "try a different
        //    approach" nudge after 3 consecutive identical calls.
        //  - tools_run_this_turn: counts tool executions since the user's last
        //    message. We refuse to honor TASK_COMPLETE / MISSION_ACCOMPLISHED
        //    if zero tools ran — that's the model trying to bail without doing
        //    the work.
        st.recent_tool_calls = Vec::with_capacity(8);
        st.tools_run_this_turn = 0;
        // Non-native-tool recovery state (persists for the whole run):
        //  - no_tool_content_turns: consecutive agent-mode turns that produced
        //    content but ZERO tool calls (native or parsed). Three in a row means
        //    the model cannot drive the tool loop — stop gracefully instead of
        //    ping-ponging "do the work" correctives until the iteration ceiling.
        //  - force_text_tool_protocol: set after the first such turn. Some models
        //    accept the native `tools` array but never emit tool_calls (observed
        //    with gemma-family fine-tunes); from then on we inject the explicit
        //    text-JSON tool protocol into the system prompt so the fallback
        //    parser can extract calls from plain content.
        st.no_tool_content_turns = 0;
        st.force_text_tool_protocol = false;
        // Action tools = anything that writes to disk or executes commands
        // (as opposed to pure recon: view_file / grep / list_files /
        // search_codebase / find_symbols / etc.). For prompts that ask the
        // agent to *do* something (write/run/build/deploy/weaponize) we
        // refuse `MISSION_ACCOMPLISHED` until at least one action tool has
        // actually run — recon alone never counts as "done".
        st.action_tools_run_this_turn = 0;
        // Act → Verify → self-fix gate state (persists across iterations for the whole run).
        // When the executor edits code, the model may not declare completion until a verify
        // (cargo check / npm typecheck) passes; failures are fed back so it self-corrects.
        st.unverified_edits = false; // a code file was edited but not yet verified clean
        st.any_rust_edit = false;    // -> verify with `cargo check` (else `npm run typecheck`)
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
        // thinking model whose answer lived in reasoning_content, or a run that hit
        // the iteration ceiling on an empty turn. Prevents the "(no response)" bug.
        st.best_response = String::new();
        // Stall guard counter: tracks consecutive empty/no-tool turns
        st.empty_stall = 0;
        // YOLO mode: count consecutive nudges to prevent infinite spin
        st.yolo_nudges = 0;
        // Trigger Phase-Wrap every N iterations to compress context → .aim.
        // Local/local models have small context windows — wrap aggressively to prevent truncation.
        // Phase-Wrap cadence. Wrapping every 3 iterations on small local models
        // was catastrophic — it dropped the model into "[system, gist, mission]"
        // before it ever finished a single tool chain, which is why local tunes
        // (abliterated, neuraldevil, etc.) started emitting LaTeX letter-spam
        // and looping. Bumping the floor keeps a real working window.
        st.phase_wrap_every = {
            let m = st.req.model.to_lowercase();
            if st.req.mode.as_deref() == Some("Harness") {
                1
            } else if st.is_local_provider {
                if Self::is_small_model_name(&m) { 12 } else { 18 }
            } else if Self::is_small_model_name(&m) {
                12
            } else {
                24
            }
        };

    }
}
