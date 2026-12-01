use super::*;

impl HadesNativeState {
    /// Drain engine events and act on the ones the shell handles. Called from
    /// the render tick, so it must stay allocation-light and never block.
    pub fn poll_engine_events(&mut self) -> bool {
        let events = crate::engine_events::drain();
        if events.is_empty() {
            return false;
        }
        let mut changed = false;
        for (event, payload) in events {
            match event.as_str() {
                "tool_permission_request" => {
                    let id = payload
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    let tool = payload
                        .get("tool")
                        .and_then(|v| v.as_str())
                        .unwrap_or("tool")
                        .to_string();
                    let level = payload
                        .get("level")
                        .and_then(|v| v.as_str())
                        .unwrap_or("dangerous")
                        .to_string();
                    // Pretty-print so a shell command or patch is readable in
                    // the dialog rather than one long escaped line.
                    let args = payload
                        .get("args")
                        .map(|a| serde_json::to_string_pretty(a).unwrap_or_else(|_| a.to_string()))
                        .unwrap_or_default();
                    if id.is_empty() {
                        continue;
                    }
                    // A forced prompt (taint guard, hard policy) is never auto-answered,
                    // and says why it is asking.
                    let forced = payload
                        .get("force_prompt")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let args = match payload.get("reason").and_then(|v| v.as_str()) {
                        Some(why) => format!("{why}\n\n{args}"),
                        None => args,
                    };
                    // Auto-approve answers immediately instead of letting the
                    // engine's 60s timeout decide.
                    if self.chat.yolo && !forced {
                        self.resolve_engine_permission(&id, true);
                    } else {
                        self.request_tool_permission(id, tool, args, level);
                    }
                    changed = true;
                }
                "update-available" => {
                    self.update_available = payload
                        .get("latest")
                        .and_then(|v| v.as_str())
                        .map(String::from);
                    self.update_url = payload
                        .get("url")
                        .and_then(|v| v.as_str())
                        .map(String::from);
                    changed = true;
                }
                "user-notification" => {
                    if let Some(msg) = payload.get("message").and_then(|v| v.as_str()) {
                        self.toast_manager.push_info(msg);
                        changed = true;
                    }
                }
                // The engine emits this throughout a turn; only the terminal
                // one carries final totals, so the intermediate ones would
                // double-count.
                "inference-progress" => {
                    let complete = payload
                        .get("status")
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| s == "complete");
                    if complete {
                        let tokens = payload
                            .get("total_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let secs = payload
                            .get("elapsed_secs")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let model = self.inference.selected_model.clone();
                        self.usage.record_turn(&model, tokens, secs);
                        self.save_usage();
                        changed = true;
                    }
                }
                "ai-tool-call" => {
                    let model = self.inference.selected_model.clone();
                    self.usage.record_tool_call(&model);
                    changed = true;
                }
                _ => {}
            }
        }
        changed
    }

    /// Drain the engine's proposal queue into the review list. Separate from
    /// `poll_engine_events` because the engine exposes this one as a pollable
    /// buffer rather than an event.
    pub fn poll_edit_proposals(&mut self) -> bool {
        let Some(services) = self.services.as_ref() else {
            return false;
        };
        let incoming: Vec<serde_json::Value> = {
            let Ok(mut q) = services.state.ai.engine.pending_proposals.lock() else {
                return false;
            };
            if q.is_empty() {
                return false;
            }
            std::mem::take(&mut *q)
        };
        let mut changed = false;
        for raw in incoming {
            if let Some(proposal) = crate::panels::proposals::EditProposal::from_json(&raw) {
                // A second proposal for the same file supersedes the first;
                // applying both in order would reapply stale content.
                if let Some(existing) = self
                    .chat
                    .proposals
                    .iter_mut()
                    .find(|p| p.path == proposal.path)
                {
                    *existing = proposal;
                } else {
                    self.chat.proposals.push(proposal);
                }
                changed = true;
            }
        }
        if changed {
            let n = self.chat.proposals.len();
            self.toast_manager
                .push_info(&format!("{n} edit(s) awaiting review — see Pending Edits"));
        }
        changed
    }

    /// Write a proposal to disk and reload any open tab for it.
    pub fn apply_proposal(&mut self, idx: usize) {
        if idx >= self.chat.proposals.len() {
            return;
        }
        let proposal = self.chat.proposals.remove(idx);
        let path = self.resolve_workspace_path(&proposal.path);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(&path, &proposal.new_content) {
            Ok(()) => {
                self.reload_tab_from_disk(&path);
                self.toast_manager
                    .push_success(&format!("Applied edit to {}", proposal.path));
            }
            Err(e) => {
                // Put it back: a failed write must not lose the proposal.
                self.chat
                    .proposals
                    .insert(idx.min(self.chat.proposals.len()), proposal);
                self.toast_manager.push_error(&format!("Write failed: {e}"));
            }
        }
    }

    pub fn apply_all_proposals(&mut self) {
        while !self.chat.proposals.is_empty() {
            let before = self.chat.proposals.len();
            self.apply_proposal(0);
            // A proposal that failed to write is re-inserted; stop rather than
            // spinning on it forever.
            if self.chat.proposals.len() >= before {
                break;
            }
        }
    }

    /// Hand the engine its answer. The engine parks a oneshot sender per
    /// request id and blocks the tool call on it; dropping the sender without
    /// sending is what made every prompt deny after a 60s stall.
    pub(crate) fn resolve_engine_permission(&mut self, id: &str, allow: bool) {
        let Some(services) = self.services.as_ref() else {
            return;
        };
        let sender = services
            .state
            .services
            .tool_permissions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        if let Some(tx) = sender {
            let _ = tx.send(allow);
        }
    }

    pub fn request_tool_permission(
        &mut self,
        id: String,
        tool: String,
        args: String,
        level: String,
    ) {
        if self.chat.yolo {
            return;
        }
        self.pending_tool_permission = Some(ToolPermissionRequest {
            id,
            tool,
            args,
            level,
        });
    }

    pub fn respond_tool_permission(&mut self, id: &str, allow: bool) {
        self.pending_tool_permission = None;
        self.resolve_engine_permission(id, allow);
        if allow {
            self.status_message = "Tool execution permitted.".to_string();
        } else {
            self.status_message = "Tool execution denied by user.".to_string();
        }
    }

    pub fn poll_ai_turn(&mut self) {
        // Both locks are released before touching `self`, so persisting the
        // finished turn cannot borrow `self` while a guard is still alive.
        let mut finished = None;
        let mut running = self.chat.thinking;
        if let Ok(t) = self.chat.turn.try_lock() {
            running = t.is_running;
            if let Ok(mut fin) = t.finished_turn.try_lock() {
                finished = fin.take();
            }
        }
        self.chat.thinking = running;
        if let Some(mut msg) = finished {
            if let Some(start) = self.chat.thinking_start.take() {
                msg.thought_duration_ms = Some(start.elapsed().as_millis() as u64);
            }
            self.chat.messages.push(msg);
            self.chat.thinking = false;
            self.sync_active_thread();
        }
    }

    pub fn cancel_ai_turn(&mut self) {
        self.acp.cancel();
        if let Ok(mut t) = self.chat.turn.lock() {
            t.is_running = false;
        }
        self.chat.thinking = false;
        self.status_message = "AI generation cancelled.".to_string();
    }
}
