use super::{sub, Flow, LoopState, ToolRun};
use crate::domain::ai::engine::autonomous::*;
use crate::domain::ai::engine::sentient::{Sentient, LOCAL_ESSENTIAL_TOOLS};
use crate::domain::ai::engine::types::*;
use anyhow::{anyhow, Result};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl Sentient {

    pub(crate) async fn snapshot_proposal(&self, st: &mut LoopState, tr: &mut ToolRun) -> Result<Flow> {
                    // Edit-review: snapshot the file BEFORE an edit tool runs so we
                    // can surface a reviewable before/after diff afterwards. Edits
                    // hit disk immediately (the tools write directly); the proposal
                    // lets the user accept (keep) or reject (revert to this snapshot).
                    const PROPOSAL_EDIT_TOOLS: &[&str] = &[
                        "write_to_file", "search_replace_edit", "apply_shadow_patch",
                        "patch_file_content", "fast_apply", "apply_patch", "str_replace",
                    ];
                    tr.proposal_path = if PROPOSAL_EDIT_TOOLS.contains(&tr.tool_name.as_str()) {
                        tr.tool_args_json.get("path").and_then(|v| v.as_str()).map(|s| s.to_string())
                    } else {
                        None
                    };
                    tr.proposal_old = tr.proposal_path.as_ref().map(|p| {
                        let root = self.ai_tools.get_root_path();
                        let full = if std::path::Path::new(p).is_absolute() { std::path::PathBuf::from(p) } else { root.join(p) };
                        std::fs::read_to_string(&full).unwrap_or_default()
                    });
        Ok(Flow::Next)
    }

    pub(crate) async fn track_call(&self, st: &mut LoopState, tr: &mut ToolRun) -> Result<Flow> {
                    // Track this call for stuck-loop detection (Cursor-style).
                    // We fingerprint name + args; if the model issues the same
                    // call 3 times in a row, we'll inject a nudge after the loop.
                    let fingerprint = format!("{}::{}", tr.tool_name, tr.tool_args_json);
                    st.recent_tool_calls.push(fingerprint);
                    if st.recent_tool_calls.len() > 8 { st.recent_tool_calls.remove(0); }
                    st.tools_run_this_turn += 1;
                    // Action vs recon classification — match the canonical
                    // tool names AFTER alias rewriting above.
                    if matches!(
                        tr.tool_name.as_str(),
                        "write_to_file"
                            | "apply_shadow_patch"
                            | "search_replace_edit"
                            | "fast_apply"
                            | "patch_file_content"
                            | "str_replace"
                            | "apply_patch"
                            | "run_command"
                            | "terminal_send_data"
                            | "create_directory"
                            | "rename_path"
                            | "remove_item"
                            // Produces a real report artifact on disk — counts as action so
                            // "audit my codebase" is satisfied by running it (not stuck nudging).
                            | "deep_security_audit"
                            | "web_security_audit"
                            | "ai_vuln_hunt"
                    ) {
                        st.action_tools_run_this_turn += 1;
                    }
        Ok(Flow::Next)
    }

    pub(crate) async fn pre_check(&self, st: &mut LoopState, tr: &mut ToolRun, iteration: usize) -> Result<Flow> {
                    // 4. SYMBOLIC GATEKEEPER: Verify code changes via Shadow VFS (non-blocking)
                    // Update planner: verifying this step
                    self.task_planner.transition_to(crate::task_planner::TaskState::Verifying(iteration)).await;
                    self.emit_event("ai-task-plan-updated", self.task_planner.current_task_metadata().await);

                    // In yolo_mode, skip pre-verification entirely — trust the sentient loop.
                    // Otherwise, run cargo check and feed any errors BACK to the AI as tool
                    // feedback so it can self-correct (never hard-reject in sentient mode).
                    let yolo = self.yolo_mode.load(Ordering::SeqCst);
                    tr.pre_check_warning = if !yolo {
                        match self.verify_code_change(&tr.tool_name, &tr.tool_args_json).await {
                            Ok(Some(errors)) => {
                                let mut verity = hades_harness::KatalepsisFilter::evaluate_verity(&errors);
                                
                                // Proper implementation: Use the specialized HadesHarness if available
                                if let Some(harness) = self.get_hades_harness() {
                                    verity = harness.validate_verity(&errors).await;
                                }

                                let error_summary = errors.iter().map(|e| e.message.clone()).collect::<Vec<_>>().join("\n");
                                println!("[Harness] Pre-check found errors for {} (verity={:.2}). Feeding back to AI.", tr.tool_name, verity);
                                let airi_lock = self.airi.lock().await;
                                if let Some(bridge) = airi_lock.as_ref() {
                                    let _ = bridge.sync_state(verity, 1.0, tr.tool_args_json["path"].as_str().map(|s| s.to_string())).await;
                                }
                                self.emit_event("hades://verity", json!({ "score": verity, "status": "Doxa", "errors": errors }));
                                Some(format!("[COMPILER PRE-CHECK] Errors detected — proceeding anyway so you can fix them:\n{}", error_summary))
                            }
                            _ => {
                                let airi_lock = self.airi.lock().await;
                                if let Some(bridge) = airi_lock.as_ref() {
                                    let _ = bridge.sync_state(1.0, 0.8, None).await;
                                }
                                self.emit_event("hades://verity", json!({ "score": 1.0, "status": "Katalepsis" }));
                                None
                            }
                        }
                    } else {
                        None
                    };
        Ok(Flow::Next)
    }

    pub(crate) async fn normalize_call(&self, st: &mut LoopState, tr: &mut ToolRun) -> Result<Flow> {
                    tr.tool_name =
                        crate::tool_aliases::canonical_tool_name(&tr.tool_call.function.name).to_string();

                    // Trigger mission progress if relevant
                    if tr.tool_name == "manage_task" {
                        self.emit_event(
                            "mission-progress",
                            json!({ "msg": "Task plan updated.", "active": true }),
                        );
                    }

                    tr.tool_args_json = serde_json::from_str(&tr.tool_call.function.arguments).unwrap_or(json!({}));

                    // PATH AUTO-CORRECTION: If the model guesses a wrong path (Linux
                    // paths like /home/user, /root, /testbed), auto-correct to the
                    // project root. This prevents the model from wasting turns
                    // exploring hallucinated directories.
                    let root_str = self.ai_tools.get_root_path().to_string_lossy().to_string();
                    if let Some(path_val) = tr.tool_args_json.get("path").and_then(|v| v.as_str()) {
                        let wrong_prefixes = ["/home/", "/root", "/testbed", "/Users/", "/workspace/"];
                        if wrong_prefixes.iter().any(|p| path_val.starts_with(p))
                            && !path_val.starts_with(&root_str) {
                            // Auto-correct: use project root instead of guessed path
                            let corrected = root_str.clone();
                            println!("[AI] Path auto-correct: {} → {}", path_val, corrected);
                            tr.tool_args_json["path"] = json!(corrected);
                        }
                    }

                    // Normalize frontend/Cursor-style argument names into the
                    // backend AiTools schema. This lets a model call either
                    // `file_write({file_path, content})` or
                    // `write_to_file({path, content})` and get real disk IO.
                    sub!(self.alias_arguments(st, tr).await?);

                    sub!(self.intercept_commands(st, tr).await?);
                    // 3. SCHEMA REPAIR (Windows Only): Fix intuitive hallucinations
                    if cfg!(target_os = "windows") {
                        self.repair_tool_arguments(&tr.tool_name, &mut tr.tool_args_json);
                    }
        Ok(Flow::Next)
    }

    pub(crate) async fn announce_tool(&self, st: &mut LoopState, tr: &mut ToolRun) -> Result<Flow> {
                    self.wait_if_paused().await; // Wait here before executing each individual tool
                    
                    if self.is_stopped() {
                         println!("[AI] Loop interrupted by stop signal before executing tool: {}", tr.tool_call.function.name);
                         return Ok(Flow::Done("Execution stopped by user.".to_string()));
                    }

                    let action_desc = format!("Executing tool: {}", tr.tool_call.function.name);
                    self.emit_event("ai-action", json!({ "action": action_desc, "tool": tr.tool_call.function.name }));

                    if let Some(ref cb) = st.on_chunk {
                        cb(&format!("[TOOL_START:{{\"name\":\"{}\",\"args\":{}}}]", 
                            tr.tool_call.function.name, 
                            serde_json::to_string(&tr.tool_call.function.arguments).unwrap_or_else(|_| "\"\"".to_string())));
                    }

                    println!("[AI TOOL EXECUTION] Tool: {}, Args: {}", tr.tool_call.function.name, tr.tool_call.function.arguments);

                    self.emit_event("ai-tool-call", json!({
                        "name": tr.tool_call.function.name, 
                        "args": tr.tool_call.function.arguments,
                        "call_id": tr.tool_call.id
                    }));
        Ok(Flow::Next)
    }

    pub(crate) async fn run_tool_calls(&self, st: &mut LoopState, iteration: usize) -> Result<Flow> {
        let tool_calls = st.chat_message.tool_calls.clone().unwrap_or_default();
                // This turn yielded executable tool calls (native, MD-JSON parsed,
                // or AutoApplied) — reset the no-tool recovery counter.
                st.no_tool_content_turns = 0;
                let prefetch_specs: Vec<(String, String)> = tool_calls
                    .iter()
                    .map(|tc| {
                        (
                            crate::tool_aliases::canonical_tool_name(&tc.function.name).to_string(),
                            tc.function.arguments.clone(),
                        )
                    })
                    .collect();
                st.prefetched = crate::streaming_tool_executor::prefetch_parallel_tools(
                    &self.tool_invoker,
                    &prefetch_specs,
                )
                .await;

                for (tool_idx, tool_call) in tool_calls.iter().enumerate() {
                    let mut tr = ToolRun::new(tool_call.clone(), tool_idx);
                    sub!(self.announce_tool(st, &mut tr).await?);

                    sub!(self.normalize_call(st, &mut tr).await?);

                    sub!(self.pre_check(st, &mut tr, iteration).await?);

                    sub!(self.track_call(st, &mut tr).await?);

                    sub!(self.snapshot_proposal(st, &mut tr).await?);

                    sub!(self.execute_tool(st, &mut tr, iteration).await?);

                    sub!(self.auto_apply_patch(st, &mut tr).await?);

                    sub!(self.queue_proposal(st, &mut tr).await?);

                    sub!(self.inject_diagnostics(st, &mut tr, iteration).await?);

                    sub!(self.record_result(st, &mut tr, iteration).await?);

                    sub!(self.track_edits(st, &mut tr).await?);
                }

                // Compress old tool results for small models to prevent context overflow.
                // Keep only the last 3 full results; summarize older ones to one-liners.
                if st.is_small_model {
                    let tool_indices: Vec<usize> = st.messages.iter().enumerate()
                        .filter(|(_, m)| m.role == "tool")
                        .map(|(i, _)| i)
                        .collect();
                    if tool_indices.len() > 3 {
                        for &idx in tool_indices.iter().take(tool_indices.len() - 3) {
                            if let Some(msg) = st.messages.get_mut(idx) {
                                let text = msg.content.as_ref().map(|c| c.to_text()).unwrap_or_default();
                                if text.len() > 200 {
                                    let first = text.lines().next().unwrap_or("");
                                    msg.content = Some(MessageContent::Text(
                                        format!("[tool result — {} chars] {}…", text.len(), truncate_bytes(first, 100))
                                    ));
                                }
                            }
                        }
                    }
                }

                return Ok(Flow::Continue); // Continue next iteration with tool results
        Ok(Flow::Next)
    }

    pub(crate) async fn intercept_commands(&self, st: &mut LoopState, tr: &mut ToolRun) -> Result<Flow> {
                    if tr.tool_name == "run_command" {
                        let hint = tr.tool_call.function.name.as_str();
                        if hint == "bash" || hint == "sh" {
                            tr.tool_args_json["shell_hint"] = json!(hint);
                        } else if let Some(cmd) =
                            tr.tool_args_json.get("command").and_then(|v| v.as_str())
                        {
                            if crate::ai_tools::ShellTranslator::prefers_git_bash(cmd) {
                                tr.tool_args_json["shell_hint"] = json!("bash");
                            }
                        }
                    }

                    // WINDOWS FILE-WRITE INTERCEPTOR: When AI uses run_command with shell redirects
                    // (e.g. echo/printf/cat > file), route to write_to_file instead.
                    // On Windows, PowerShell echo > file creates UTF-16 BOM garbage.
                    if tr.tool_name == "run_command" {
                        if let Some(cmd) = tr.tool_args_json.get("command").and_then(|v| v.as_str()) {
                            if let Some(write_args) = Self::try_intercept_file_write(cmd) {
                                println!("[Intercept] Routing run_command file-write to write_to_file: {}", cmd);
                                tr.tool_name = "write_to_file".to_string();
                                tr.tool_args_json = write_args;
                            } else if let Some(intercept) =
                                crate::ripgrep_search::try_intercept_shell_grep(cmd)
                            {
                                if intercept.prefix.is_none() {
                                    println!(
                                        "[Intercept] Routing shell grep/rg → ripgrep grep tool: {}",
                                        cmd.lines().last().unwrap_or(cmd)
                                    );
                                    tr.tool_name = "grep".to_string();
                                    tr.tool_args_json = intercept.args;
                                }
                                // Compound `curl && rg` stays run_command — run_command runs prefix then grep.
                            }
                        }
                    }

        Ok(Flow::Next)
    }

    pub(crate) async fn alias_arguments(&self, st: &mut LoopState, tr: &mut ToolRun) -> Result<Flow> {
                    if tr.tool_args_json.get("path").is_none() {
                        if let Some(file_path) = tr.tool_args_json.get("file_path").cloned() {
                            tr.tool_args_json["path"] = file_path;
                        }
                    }
                    if tr.tool_name == "str_replace" {
                        if tr.tool_args_json.get("old_str").is_none() {
                            if let Some(old) = tr.tool_args_json.get("old_string").cloned() {
                                tr.tool_args_json["old_str"] = old;
                            } else if let Some(target) = tr.tool_args_json.get("target").cloned() {
                                tr.tool_args_json["old_str"] = target;
                            }
                        }
                        if tr.tool_args_json.get("new_str").is_none() {
                            if let Some(new_value) = tr.tool_args_json.get("new_string").cloned() {
                                tr.tool_args_json["new_str"] = new_value;
                            } else if let Some(replacement) = tr.tool_args_json.get("replacement").cloned() {
                                tr.tool_args_json["new_str"] = replacement;
                            }
                        }
                    }
                    if tr.tool_name == "find_by_name"
                        && tr.tool_args_json.get("pattern").is_none()
                    {
                        if let Some(pattern) = tr.tool_args_json.get("pattern_or_path").cloned()
                            .or_else(|| tr.tool_args_json.get("file_pattern").cloned())
                        {
                            tr.tool_args_json["pattern"] = pattern;
                        }
                    }
                    if tr.tool_name == "list_files"
                        && tr.tool_args_json.get("path").is_none()
                    {
                        if let Some(dir) = tr.tool_args_json.get("directory").cloned() {
                            tr.tool_args_json["path"] = dir;
                        }
                    }
        Ok(Flow::Next)
    }
}
