use super::{Flow, LoopState, ToolRun};
use crate::domain::ai::engine::sentient::Sentient;
use crate::domain::ai::engine::types::*;
use anyhow::Result;
use serde_json::json;
use std::sync::atomic::Ordering;

/// Bounds concurrent fire-and-forget auto-learn tasks: an agent writing a
/// burst of files must not spawn one unbounded task per write.
static AUTO_LEARN_PERMITS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

impl Sentient {
    pub(crate) async fn execute_tool(&self, st: &mut LoopState, tr: &mut ToolRun, iteration: usize) -> Result<Flow> {
                    // PreToolUse hooks (.claude/settings.json, Claude-Code format):
                    // a hook may block a call before it runs.
                    let hook_root = self.ai_tools.get_root_path();
                    let pre_hook = crate::domain::ai::engine::tool_hooks::run_pre_tool_hooks(
                        &hook_root, &tr.tool_name, &tr.tool_args_json,
                    ).await;

                    // Execute the tool — with optional permission gate for dangerous ops.
                    // permission_senders lets the frontend dialog approve/deny before the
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
                                st.tainted,
                                st.skill_allowed.as_deref(),
                            )
                            .await
                            .map_err(|e| e.to_string())
                    };
                    self.track_taint(st, tr);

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

    /// Taint bookkeeping for the auto-mode guard: a confirmed (or at least
    /// executed) Dangerous call clears it; untrusted input sets it again.
    fn track_taint(&self, st: &mut LoopState, tr: &ToolRun) {
        use crate::domain::ai::tool_invoker::{classify_tool, ToolLevel};
        let denied = tr.tool_result.as_ref().is_ok_and(|v| v.get("status").and_then(|s| s.as_str()) == Some("denied"));
        if denied {
            return;
        }
        if matches!(classify_tool(&tr.tool_name), ToolLevel::Dangerous) {
            st.tainted = false;
        }
        self.track_skill(st, tr);
        if super::taint::taints_context(&self.ai_tools.get_root_path(), &tr.tool_name, &tr.tool_args_json) {
            st.tainted = true;
        }
    }

    /// An active skill's `allowed-tools` narrows the tool set for the rest of
    /// the turn; a later skill can only narrow it further, never widen it.
    fn track_skill(&self, st: &mut LoopState, tr: &ToolRun) {
        if crate::tool_aliases::canonical_tool_name(&tr.tool_name) != "use_skill" {
            return;
        }
        let Some(v) = tr.tool_result.as_ref().ok() else { return };
        let Some(list) = v.get("allowed_tools").and_then(|a| a.as_array()) else { return };
        let list: Vec<String> = list.iter().filter_map(|t| t.as_str().map(String::from)).collect();
        st.skill_allowed = Some(match st.skill_allowed.take() {
            None => list,
            Some(prev) => prev.into_iter().filter(|t| crate::domain::skills::policy::permits(Some(&list), t)).collect(),
        });
    }

    pub(crate) async fn auto_apply_patch(&self, _st: &mut LoopState, tr: &mut ToolRun) -> Result<Flow> {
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

    pub(crate) async fn queue_proposal(&self, _st: &mut LoopState, tr: &mut ToolRun) -> Result<Flow> {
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

    pub(crate) async fn inject_diagnostics(&self, _st: &mut LoopState, tr: &mut ToolRun, _iteration: usize) -> Result<Flow> {
                    // After any file write/edit, inject LSP/compiler diagnostics so AI self-corrects
                    let file_write_tools = ["write_to_file", "str_replace", "search_replace_edit", "patch_file_content", "apply_shadow_patch"];
                    if file_write_tools.contains(&tr.tool_name.as_str()) {
                        if let Ok(ref mut val) = tr.tool_result {
                            if val["status"].as_str() == Some("success") && val["changed"].as_bool() != Some(false) {
                                let path = tr.tool_args_json["path"].as_str().unwrap_or("");
                                if !path.is_empty() {
                                    // For Rust files: run cargo check and inject compiler errors so the
                                    // model self-corrects on the next iteration. dev_cargo_diagnostics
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
                    // Every tool result is data the model did not write and the user
                    // did not type: fence it (web tools already carry their own fence).
                    let already_fenced = crate::domain::ai::provenance::ProvenanceConfig::from_env().enabled
                        && crate::domain::tools::registry::AiTools::is_external_tool(
                            crate::tool_aliases::canonical_tool_name(&tr.tool_name),
                        );
                    let tool_result_text = if already_fenced {
                        tool_result_text
                    } else {
                        crate::domain::ai::provenance::fence_all(&tool_result_text, &format!("tool:{}", tr.tool_name))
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
                    if st.cap_messages() {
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

    pub(crate) async fn track_edits(&self, st: &mut LoopState, tr: &mut ToolRun) -> Result<Flow> {
        if tr.tool_name == "write_to_file"
            && tr.tool_result.as_ref().is_ok_and(|v| v["changed"].as_bool() == Some(false))
        {
            return Ok(Flow::Next);
        }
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
}
