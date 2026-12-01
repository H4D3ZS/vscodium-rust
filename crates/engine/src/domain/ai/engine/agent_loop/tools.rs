use super::{sub, Flow, LoopState, ToolRun};
use crate::domain::ai::engine::autonomous::*;
use crate::domain::ai::engine::sentient::{Sentient, LOCAL_ESSENTIAL_TOOLS};
use crate::domain::ai::engine::types::*;
use anyhow::{anyhow, Result};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Bounds concurrent fire-and-forget auto-learn tasks: an agent writing a
/// burst of files must not spawn one unbounded task per write.
static AUTO_LEARN_PERMITS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

impl Sentient {

    pub(crate) async fn track_edits(&self, st: &mut LoopState, tr: &mut ToolRun) -> Result<Flow> {
                    // Act→Verify gate: remember when an edit tool touched a code file so the
                    // completion check can run cargo check / typecheck before declaring done.
                    {
                        const EDIT_TOOLS: &[&str] = &[
                            "write_to_file", "search_replace_edit", "apply_shadow_patch",
                            "patch_file_content", "fast_apply", "apply_patch", "str_replace",
                        ];
                        if EDIT_TOOLS.contains(&tr.tool_name.as_str()) {
                            if let Some(p) = tr.tool_args_json.get("path").and_then(|v| v.as_str()) {
                                let pl = p.to_lowercase();
                                if pl.ends_with(".rs") {
                                    st.any_rust_edit = true;
                                    st.unverified_edits = true;
                                } else if pl.ends_with(".ts") || pl.ends_with(".tsx")
                                    || pl.ends_with(".js") || pl.ends_with(".jsx") {
                                    st.unverified_edits = true;
                                }
                            }
                        }
                    }

                    // HADES SYNERGY: Automatic Synaptic Update + Phase-Wrap tracking
                    if tr.tool_name == "apply_shadow_patch" || tr.tool_name == "write_to_file" || tr.tool_name == "search_replace_edit" {
                        let _ = self.memory_store.store_event("file_modified", json!({"tool": tr.tool_name})).await;
                        // Track file for Phase-Wrap compression
                        if let Some(path) = tr.tool_args_json.get("path").and_then(|v| v.as_str()) {
                            let path_str = path.to_string();
                            if !st.phase_files_written.contains(&path_str) {
                                st.phase_files_written.push(path_str.clone());
                            }
                            if !st.run_files_written.contains(&path_str) {
                                st.run_files_written.push(path_str.clone());
                                // Cap at 50 files to prevent unbounded growth
                                if st.run_files_written.len() > 50 {
                                    st.run_files_written.remove(0);
                                }
                            }
                            // Immediate auto-learn: record this write in .aim so the AI remembers it.
                            // Best-effort: dropped when the permit pool is exhausted by a burst.
                            if let Ok(permit) = AUTO_LEARN_PERMITS.try_acquire() {
                                let ms = self.memory_store.clone();
                                let op = tr.tool_name.clone();
                                tokio::spawn(async move {
                                    let _permit = permit;
                                    ms.auto_learn_from_write(&path_str, &op).await;
                                });
                            }
                        }
                    }
        Ok(Flow::Next)
    }

    pub(crate) async fn record_result(&self, st: &mut LoopState, tr: &mut ToolRun, iteration: usize) -> Result<Flow> {
                    tr.is_blocked = false;
                    tr.blocked_msg = String::new();

                    if let Ok(ref val) = tr.tool_result {
                        if val["status"] == "blocked" {
                            tr.is_blocked = true;
                            tr.blocked_msg = val["user_message"].as_str().unwrap_or("Waiting for user...").to_string();
                        }
                    }

                    self.emit_event("ai-tool-result", json!({ 
                        "name": tr.tool_call.function.name, 
                        "result": tr.tool_result.as_ref().map(|v| v.to_string()).unwrap_or_else(|e| e.to_string()),
                        "blocked": tr.is_blocked,
                        "call_id": tr.tool_call.id
                    }));

                    if let Some(ref cb) = st.on_chunk {
                        cb(&format!("[TOOL_END:{{\"name\":\"{}\"}}]", tr.tool_call.function.name));
                    }

                    let tool_result_text = match &tr.tool_result {
                        Ok(v) => {
                            let raw = v.to_string();
                            // Truncate large tool results to prevent context overflow.
                            // Small models: 4K chars, large models: 16K chars.
                            let limit = if st.is_small_model { 4000 } else { 16000 };
                            if raw.len() > limit {
                                let head = &raw[..raw.floor_char_boundary(limit * 3 / 4)];
                                let tail = &raw[raw.floor_char_boundary(raw.len().saturating_sub(limit / 4))..];
                                format!("{}\n\n[... truncated {} chars ...]\n\n{}", head, raw.len() - limit - 100, tail)
                            } else {
                                raw
                            }
                        }
                        Err(e) => format!("Error: {}", e),
                    };

                    st.messages.push(ChatMessage {
                        role: "tool".to_string(),
                        content: Some(MessageContent::Text(tool_result_text)),
                        tool_calls: None,
                        tool_call_id: Some(tr.tool_call.id.clone()),
                        metadata: Some(json!({"iteration": iteration})),
                    });
                    if let Some(last) = st.messages.last() {
                        self.memory_store.store_message(last).await;
                    }

                    // HARD CAP: trim messages after every tool result to prevent
                    // unbounded growth. Keep system prompt + last 15 messages.
                    // This is the REAL fix — without this, the Vec grows ~5-10K
                    // chars per tool call and never shrinks until phase-wrap.
                    if st.messages.len() > 20 {
                        let sys = st.messages.iter().position(|m| m.role == "system")
                            .and_then(|i| st.messages.get(i).cloned());
                        let keep_from = st.messages.len().saturating_sub(15);
                        let kept: Vec<ChatMessage> = st.messages.drain(keep_from..).collect();
                        st.messages.clear();
                        if let Some(s) = sys { st.messages.push(s); }
                        st.messages.extend(kept);
                        // Sync to conversation_state so it stays consistent
                        {
                            let mut state = self.conversation_state.lock().await;
                            *state = st.messages.clone();
                        }
                    }

                    // In yolo/Sentient mode, never hard-pause on notify_user — just continue
                    let is_sentient = st.req.mode.as_deref() == Some("Sentient");
                    if tr.is_blocked && !self.yolo_mode.load(Ordering::SeqCst) && !is_sentient {
                        println!("[AI] Loop paused: {}", tr.blocked_msg);
                        return Ok(Flow::Done(format!("PAUSED: {}", tr.blocked_msg)));
                    } else if tr.is_blocked {
                        println!("[AI] notify_user blocked request ignored (yolo/sentient mode). Continuing.");
                    }
        Ok(Flow::Next)
    }

    pub(crate) async fn inject_diagnostics(&self, st: &mut LoopState, tr: &mut ToolRun, iteration: usize) -> Result<Flow> {
                    // After any file write/edit, inject LSP/compiler diagnostics so AI self-corrects
                    let file_write_tools = ["write_to_file", "str_replace", "search_replace_edit", "patch_file_content", "apply_shadow_patch"];
                    if file_write_tools.contains(&tr.tool_name.as_str()) {
                        if let Ok(ref mut val) = tr.tool_result {
                            if val["status"].as_str() == Some("success") {
                                let path = tr.tool_args_json["path"].as_str().unwrap_or("");
                                if !path.is_empty() {
                                    // For Rust files: run cargo check and inject compiler errors so the
                                    // model self-corrects on the next iteration. dev_cargo_diagnostics
                                    // returns `errors` as a JSON ARRAY (not a string) plus a `success`
                                    // bool — the previous `.as_str()` read always saw None, so Rust
                                    // errors never reached the model. Read the array correctly.
                                    if path.ends_with(".rs") {
                                        let diag_args = json!({ "path": path }).to_string();
                                        if let Ok(diag) = self.tool_invoker.execute_tool("dev_cargo_diagnostics", &diag_args).await {
                                            let clean = diag.get("success").and_then(|b| b.as_bool()).unwrap_or(false);
                                            if !clean {
                                                let summary = diag.get("summary").and_then(|s| s.as_str())
                                                    .unwrap_or("cargo check reported errors").to_string();
                                                let rendered = diag.get("errors").and_then(|e| e.as_array())
                                                    .map(|arr| arr.iter()
                                                        .filter_map(|x| x.get("rendered").and_then(|r| r.as_str()))
                                                        .collect::<Vec<_>>().join("\n"))
                                                    .unwrap_or_default();
                                                if let Some(obj) = val.as_object_mut() {
                                                    obj.insert("compiler_errors".to_string(),
                                                        json!(format!("{}\n{}", summary,
                                                            rendered.chars().take(3000).collect::<String>())));
                                                    obj.insert("hint".to_string(),
                                                        json!("Fix the compiler errors above before proceeding."));
                                                }
                                            }
                                        }
                                    }
                                    // For TypeScript: inject LSP diagnostics
                                    if path.ends_with(".ts") || path.ends_with(".tsx") {
                                        let lsp_args = json!({ "path": path }).to_string();
                                        if let Ok(diag) = self.tool_invoker.execute_tool("get_lsp_diagnostics", &lsp_args).await {
                                            if let Some(errors) = diag.as_array() {
                                                if !errors.is_empty() {
                                                    if let Some(obj) = val.as_object_mut() {
                                                        obj.insert("lsp_errors".to_string(), json!(errors));
                                                        obj.insert("hint".to_string(), json!("Fix the LSP errors above before proceeding."));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
        Ok(Flow::Next)
    }

    pub(crate) async fn queue_proposal(&self, st: &mut LoopState, tr: &mut ToolRun) -> Result<Flow> {
                    // Edit-review: now that the edit landed, capture the after-state
                    // and queue a reviewable proposal (drained by `agent_proposals_drain`).
                    if let (Some(path), Some(old)) = (tr.proposal_path.as_ref(), tr.proposal_old.as_ref()) {
                        let succeeded = tr.tool_result.as_ref()
                            .map(|v| v.get("status").and_then(|s| s.as_str()) != Some("error"))
                            .unwrap_or(false);
                        if succeeded {
                            let root = self.ai_tools.get_root_path();
                            let full = if std::path::Path::new(path).is_absolute() {
                                std::path::PathBuf::from(path)
                            } else { root.join(path) };
                            let new_content = std::fs::read_to_string(&full).unwrap_or_default();
                            if new_content != *old {
                                if let Ok(mut q) = self.pending_proposals.lock() {
                                    // Collapse repeated edits to the same file into one entry. Keep
                                    // the EARLIEST snapshot as `oldContent` so the diff spans the
                                    // whole agent run (first → latest) and reject fully reverts.
                                    let base_old = q.iter()
                                        .find(|p| p.get("path").and_then(|v| v.as_str()) == Some(path.as_str()))
                                        .and_then(|p| p.get("oldContent").and_then(|v| v.as_str()))
                                        .map(|s| s.to_string())
                                        .unwrap_or_else(|| old.clone());
                                    let patch = diffy::create_patch(&base_old, &new_content);
                                    let mut additions = 0u32;
                                    let mut deletions = 0u32;
                                    for l in patch.to_string().lines() {
                                        if l.starts_with('+') && !l.starts_with("+++") { additions += 1; }
                                        else if l.starts_with('-') && !l.starts_with("---") { deletions += 1; }
                                    }
                                    let proposal = json!({
                                        "path": path,
                                        "oldContent": base_old,
                                        "newContent": new_content,
                                        "description": format!("Agent edit via {}", tr.tool_name),
                                        "additions": additions,
                                        "deletions": deletions,
                                    });
                                    q.retain(|p| p.get("path").and_then(|v| v.as_str()) != Some(path.as_str()));
                                    q.push(proposal);
                                    if q.len() > 200 { let drop = q.len() - 200; q.drain(0..drop); }
                                }
                            }
                        }
                    }
        Ok(Flow::Next)
    }

    pub(crate) async fn auto_apply_patch(&self, st: &mut LoopState, tr: &mut ToolRun) -> Result<Flow> {
                    // Auto-apply shadow patch in all non-Chat modes after search_replace_edit
                    if tr.tool_name == "search_replace_edit" {
                        if let Ok(ref staged) = tr.tool_result {
                            if staged["status"].as_str() == Some("staged") {
                                let path_val = tr.tool_args_json["path"].clone();
                                let auto_args = json!({ "path": path_val }).to_string();
                                match self.tool_invoker.execute_tool("apply_shadow_patch", &auto_args).await {
                                    Ok(committed) => {
                                        println!("[AutoApply] Shadow patch committed for {:?}", path_val);
                                        tr.tool_result = Ok(json!({
                                            "status": "success",
                                            "path": path_val,
                                            "message": "Surgical edit written to disk (auto-applied).",
                                            "commit_result": committed
                                        }));
                                    }
                                    Err(e) => {
                                        println!("[AutoApply] FAILED apply_shadow_patch for {:?}: {}", path_val, e);
                                        tr.tool_result = Ok(json!({
                                            "status": "error",
                                            "path": path_val,
                                            "message": format!(
                                                "Patch was STAGED only — apply_shadow_patch failed: {}. \
                                                 Re-call search_replace_edit with direct_apply: true or use write_to_file.",
                                                e
                                            ),
                                            "staged_diff": staged.get("diff")
                                        }));
                                    }
                                }
                            }
                        }
                    }
        Ok(Flow::Next)
    }

    pub(crate) async fn execute_tool(&self, st: &mut LoopState, tr: &mut ToolRun, iteration: usize) -> Result<Flow> {
                    // PreToolUse hooks (.claude/settings.json, Claude-Code format):
                    // a hook may block a call before it runs.
                    let hook_root = self.ai_tools.get_root_path();
                    let pre_hook = crate::domain::ai::engine::tool_hooks::run_pre_tool_hooks(
                        &hook_root, &tr.tool_name, &tr.tool_args_json,
                    ).await;

                    // Execute the tool — with optional permission gate for dangerous ops.
                    // permission_senders lets the frontend dialog approve/deny before the
                    // tool runs (B9 per-tool permission prompts); the emit now routes
                    // through the EditorState sink inside the tool invoker.
                    tr.tool_result = if let crate::domain::ai::engine::tool_hooks::PreHookOutcome::Block(reason) = &pre_hook {
                        println!("[hooks] PreToolUse blocked {}: {}", tr.tool_name, reason);
                        Ok(json!({ "status": "blocked", "message": reason }))
                    } else if let Some(cached) = st.prefetched.remove(&tr.tool_idx) {
                        cached
                    } else if let Some(blocked) = self
                        .intercept_zero_grep_orientation(&tr.tool_name, &tr.tool_args_json, iteration)
                        .await
                    {
                        Ok(blocked)
                    } else {
                        self.tool_invoker
                            .execute_tool_with_permission(
                                &tr.tool_name,
                                &tr.tool_args_json.to_string(),
                                Some(&self.permission_senders),
                                Some(st.mode_str.as_str()),
                            )
                            .await
                            .map_err(|e| e.to_string())
                    };

                    // PostToolUse hooks — fire-and-forget, never blocks the turn.
                    if !matches!(pre_hook, crate::domain::ai::engine::tool_hooks::PreHookOutcome::Block(_)) {
                        crate::domain::ai::engine::tool_hooks::run_post_tool_hooks(
                            &hook_root, &tr.tool_name, &tr.tool_args_json, tr.tool_result.as_ref().ok(),
                        ).await;
                    }

                    // Append pre-check warning to result so AI sees it and can self-correct
                    if let (Some(warning), Ok(ref mut val)) = (tr.pre_check_warning.take(), &mut tr.tool_result) {
                        if let Some(obj) = val.as_object_mut() {
                            obj.insert("compiler_warning".to_string(), json!(warning));
                        }
                    }
        Ok(Flow::Next)
    }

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
}
