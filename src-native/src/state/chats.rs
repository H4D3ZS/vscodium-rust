use super::*;

#[derive(Clone)]
pub struct TrajectoryState {
    /// Trajectory panel: substring filter over the execution timeline.
    pub filter: String,
    pub failures_only: bool,
    /// Row indices whose detail (tool args/output, reasoning) is expanded.
    pub expanded: std::collections::HashSet<usize>,
}

#[derive(Clone)]
pub struct ChatState {
    pub composer: String,
    pub messages: Vec<ChatMessage>,
    pub thinking: bool,
    pub turn: Arc<Mutex<AiTurnState>>,
    pub threads: Vec<AgentThread>,
    pub active_thread: usize,
    /// Conversation history has unsaved changes. A streaming answer mutates the
    /// transcript on every token, so the write is debounced rather than
    /// immediate (see `flush_chats_if_due`).
    pub dirty: bool,
    pub saved_at: Option<std::time::Instant>,
    /// Search text for the conversation history. Empty means "list by recency",
    /// which is what the panel showed before search existed.
    pub history_query: String,
    /// Show archived conversations in the thread list.
    pub show_archived: bool,
    /// Highlighted row in the slash-command palette.
    pub slash_selected: usize,
    pub yolo: bool,
    pub continuous: bool,
    pub model_picker_open: bool,
    pub mode_picker_open: bool,
    pub expanded_thoughts: std::collections::HashSet<usize>,
    pub live_thought_expanded: bool,
    pub copied_msg_idx: Option<usize>,
    /// Extra history revealed in the chat panel: thread id and message count.
    pub(crate) revealed: Option<(String, usize)>,
    pub editing_msg_idx: Option<usize>,
    pub edit_msg_input: String,
    pub thinking_start: Option<std::time::Instant>,
    pub current_thought: Option<crate::ui::AiThought>,
    pub reasoning_active: bool,
    /// Model edits awaiting review, newest last.
    pub proposals: Vec<crate::panels::proposals::EditProposal>,
}

impl HadesNativeState {
    pub fn load_persisted_kortex_messages(workspace_root: &Path) -> Vec<ChatMessage> {
        let aim_path = workspace_root.join(".aim").join("memory.aim");
        if !aim_path.exists() {
            return Vec::new();
        }
        if let Ok(bytes) = std::fs::read(&aim_path) {
            let mut header_end = 0;
            let mut depth = 0;
            let mut in_string = false;
            let mut escaped = false;
            for (i, &b) in bytes.iter().enumerate() {
                if escaped { escaped = false; continue; }
                match b {
                    b'\\' => escaped = true,
                    b'"' => in_string = !in_string,
                    b'{' if !in_string => depth += 1,
                    b'}' if !in_string => {
                        depth -= 1;
                        if depth == 0 {
                            header_end = i + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if header_end > 0 {
                if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes[..header_end]) {
                    if let Some(msgs_val) = val.get("kortex").and_then(|k| k.get("session_messages")).and_then(|m| m.as_array()) {
                        let mut msgs = Vec::new();
                        for item in msgs_val {
                            let role = item.get("role").and_then(|r| r.as_str()).unwrap_or("user");
                            if role == "system" {
                                continue;
                            }
                            let content_str = if let Some(s) = item.get("content").and_then(|c| c.as_str()) {
                                s.to_string()
                            } else if let Some(obj) = item.get("content").and_then(|c| c.as_object()) {
                                obj.get("Text").or_else(|| obj.get("text")).and_then(|v| v.as_str()).unwrap_or("").to_string()
                            } else {
                                String::new()
                            };
                            let trimmed = content_str.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            // Guard: Skip if content is internal prompt preamble
                            if trimmed.starts_with("PROJECT ROOT:") || trimmed.starts_with("You are a coding agent") || trimmed.contains("Behaviour\n- Do the work") {
                                continue;
                            }
                            let is_user = role == "user";
                            let m = if is_user {
                                ChatMessage::user(content_str)
                            } else {
                                ChatMessage::assistant(content_str)
                            };
                            msgs.push(m);
                        }
                        return msgs;
                    }
                }
            }
        }
        Vec::new()
    }

    /// Permanently delete local agent conversation data: in-memory threads
    /// plus the workspace `.aim/` memory files that back persisted sessions.
    pub fn purge_conversation_cache(&mut self) -> usize {
        let mut removed = 0usize;
        let aim_dir = self.workspace.root.join(".aim");
        if aim_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&aim_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.extension().map(|x| x == "aim").unwrap_or(false)
                        && std::fs::remove_file(&p).is_ok()
                    {
                        removed += 1;
                    }
                }
            }
        }
        self.chat.messages.clear();
        for t in &mut self.chat.threads {
            t.messages.clear();
        }
        self.chat.active_thread = 0;
        // Empty threads are dropped on save, so this also empties chats.json.
        self.flush_chats_now();
        let note = if removed == 0 {
            "Conversation cache cleared (no .aim memory files found).".to_string()
        } else {
            format!("Purged {removed} .aim memory file(s) and cleared all threads.")
        };
        self.toast_manager.push_success(&note);
        removed
    }

    pub fn clear_ai_chat(&mut self) {
        self.chat.messages.clear();
    }

    pub fn set_thought(&mut self, logic: &str, action: &str, confidence: Option<f32>) {
        self.chat.current_thought = Some(crate::ui::AiThought::new(logic, action, confidence));
    }

    pub fn clear_thought(&mut self) {
        self.chat.current_thought = None;
    }

    pub(crate) fn chats_path(&self) -> std::path::PathBuf {
        chat_store::history_path(self.session_dir.as_deref())
    }

    /// Restore conversations from disk. The in-memory placeholder thread is
    /// kept only when there is no history to show.
    pub fn load_chats(&mut self) {
        let threads = chat_store::load(&self.chats_path());
        if threads.is_empty() {
            return;
        }
        self.chat.threads = threads;
        // Resume the most recent live conversation; archived ones stay put.
        let idx = self
            .chat.threads
            .iter()
            .position(|t| !t.archived)
            .unwrap_or(0);
        self.chat.active_thread = idx;
        self.chat.messages = self.chat.threads[idx].messages.clone();
    }

    /// Copy the live transcript into the active thread and stamp it. Call after
    /// any change to `chat_messages`.
    pub fn sync_active_thread(&mut self) {
        let messages = self.chat.messages.clone();
        let workspace = (self.workspace.is_open && self.workspace.root.is_dir())
            .then(|| self.workspace.root.clone());
        if let Some(t) = self.chat.threads.get_mut(self.chat.active_thread) {
            t.messages = messages;
            t.updated_at = chat_store::now_secs();
            if t.workspace.is_none() {
                t.workspace = workspace;
            }
            t.retitle_from_first_message();
        }
        self.chat.dirty = true;
    }

    /// Write history if it changed and the last write was long enough ago.
    /// Driven by the render tick, so a streaming turn costs one write every
    /// couple of seconds instead of one per token.
    pub fn flush_chats_if_due(&mut self) {
        if !self.chat.dirty {
            return;
        }
        let due = self
            .chat.saved_at
            .map(|t| t.elapsed() >= std::time::Duration::from_secs(2))
            .unwrap_or(true);
        if due {
            self.flush_chats_now();
        }
    }

    pub fn flush_chats_now(&mut self) {
        chat_store::save(&self.chats_path(), &self.chat.threads);
        self.chat.dirty = false;
        self.chat.saved_at = Some(std::time::Instant::now());
    }

    /// Pull in every Claude Code session on this machine.
    ///
    /// Idempotent: a session already imported is refreshed in place, keeping
    /// whatever the user pinned or archived, so pressing this twice does not
    /// double the history.
    pub fn import_claude_sessions(&mut self) {
        let report = ::engine::domain::shell::claude_import::import_from_home(
            &mut self.chat.threads,
        );
        if report.imported == 0 && report.replaced == 0 {
            self.toast_manager
                .push_info("No Claude Code sessions found under ~/.claude/projects");
            return;
        }
        chat_store::sort(&mut self.chat.threads);
        self.flush_chats_now();
        let mut msg = format!("Imported {} conversation(s)", report.imported);
        if report.replaced > 0 {
            msg.push_str(&format!(", refreshed {}", report.replaced));
        }
        if report.unreadable > 0 {
            msg.push_str(&format!(", {} unreadable", report.unreadable));
        }
        self.toast_manager.push_success(&msg);
    }

    /// Threads to draw, newest first, pinned on top. Scoped to the current
    /// workspace when one is open — a conversation about another project is
    /// noise here — plus anything not tagged with a workspace yet.
    pub fn visible_threads(&self) -> Vec<(usize, &AgentThread)> {
        let root = (self.workspace.is_open && self.workspace.root.is_dir())
            .then(|| self.workspace.root.clone());
        let mut rows: Vec<(usize, &AgentThread)> = self
            .chat.threads
            .iter()
            .enumerate()
            .filter(|(idx, t)| {
                if t.archived && !self.chat.show_archived {
                    // The active conversation stays visible even if archived,
                    // so the list can never disagree with the open transcript.
                    return *idx == self.chat.active_thread;
                }
                match (&root, &t.workspace) {
                    (Some(root), Some(ws)) => ws == root,
                    _ => true,
                }
            })
            .collect();
        rows.sort_by(|(_, a), (_, b)| {
            b.pinned.cmp(&a.pinned).then(b.updated_at.cmp(&a.updated_at))
        });
        rows
    }

    /// Write a conversation to `~/Downloads/<title>.md` (or the home dir) and
    /// report where it went.
    pub fn export_thread(&mut self, idx: usize) {
        let Some(thread) = self.chat.threads.get(idx).cloned() else {
            return;
        };
        let md = chat_store::to_markdown(&thread);
        let stem: String = thread
            .title
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
            .collect();
        let stem = stem.trim_matches('-').to_string();
        let name = if stem.is_empty() { "conversation".to_string() } else { stem };
        let dir = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from("."));
        let path = dir.join(format!("{name}.md"));
        match std::fs::write(&path, md) {
            Ok(()) => self
                .toast_manager
                .push_success(&format!("Exported to {}", path.display())),
            Err(e) => self.toast_manager.push_error(&format!("Export failed: {e}")),
        }
    }

    pub fn toggle_pin_thread(&mut self, idx: usize) {
        if let Some(t) = self.chat.threads.get_mut(idx) {
            t.pinned = !t.pinned;
            self.chat.dirty = true;
            self.flush_chats_now();
        }
    }

    pub fn toggle_archive_thread(&mut self, idx: usize) {
        if let Some(t) = self.chat.threads.get_mut(idx) {
            t.archived = !t.archived;
            self.chat.dirty = true;
            self.flush_chats_now();
        }
    }

    pub fn create_agent_thread(&mut self) {
        // Save current messages to active thread before creating new one
        self.sync_active_thread();

        let count = self.chat.threads.len() + 1;
        let thread = AgentThread {
            id: format!("thread-{}", chat_store::now_secs()),
            title: format!("New Conversation {count}"),
            created_at: chrono::Local::now().format("%H:%M:%S").to_string(),
            updated_at: chat_store::now_secs(),
            workspace: (self.workspace.is_open && self.workspace.root.is_dir())
                .then(|| self.workspace.root.clone()),
            ..Default::default()
        };
        self.chat.threads.push(thread);
        self.chat.active_thread = self.chat.threads.len() - 1;
        self.chat.messages.clear();
        self.flush_chats_now();
    }

    pub fn select_agent_thread(&mut self, idx: usize) {
        if idx < self.chat.threads.len() {
            self.sync_active_thread();
            self.chat.active_thread = idx;
            self.chat.messages = self.chat.threads[idx].messages.clone();
            self.flush_chats_now();
        }
    }

    /// Open a thread by its id. Returns false when no thread has that id.
    ///
    /// Search results are ranked, so a hit's position says nothing about its
    /// index in `agent_threads` — selecting by position would open whichever
    /// conversation happened to sit there.
    pub fn select_agent_thread_by_id(&mut self, id: &str) -> bool {
        match self.chat.threads.iter().position(|t| t.id == id) {
            Some(idx) => {
                self.select_agent_thread(idx);
                true
            }
            None => false,
        }
    }

    /// Close thread `idx`. Keeps the transcript bookkeeping consistent:
    /// indices after a removal shift correctly, and the live `chat_messages`
    /// is re-synced when the active thread is the one being closed (so the
    /// removed thread's messages cannot bleed into another conversation).
    pub fn close_agent_thread(&mut self, idx: usize) {
        if idx >= self.chat.threads.len() {
            return;
        }
        if self.chat.threads.len() == 1 {
            // Last thread: reset it to a fresh conversation instead of deleting.
            self.chat.threads[0].messages.clear();
            self.chat.messages.clear();
            self.chat.active_thread = 0;
            self.status_message = "Chat history cleared.".to_string();
            self.flush_chats_now();
            return;
        }
        let was_active = idx == self.chat.active_thread;
        self.chat.threads.remove(idx);
        if was_active {
            if self.chat.active_thread >= self.chat.threads.len() {
                self.chat.active_thread = self.chat.threads.len() - 1;
            }
            self.chat.messages = self.chat.threads[self.chat.active_thread].messages.clone();
        } else if idx < self.chat.active_thread {
            self.chat.active_thread -= 1;
        }
        self.flush_chats_now();
    }

    pub(crate) fn active_thread_id(&self) -> &str {
        self.chat.threads
            .get(self.chat.active_thread)
            .map(|t| t.id.as_str())
            .unwrap_or_default()
    }

    pub(crate) fn chat_revealed_count(&self) -> usize {
        match &self.chat.revealed {
            Some((id, count)) if id.as_str() == self.active_thread_id() => *count,
            _ => 0,
        }
    }

    /// Index of the first chat message the panel draws.
    pub fn chat_window_start(&self) -> usize {
        self.chat.messages
            .len()
            .saturating_sub(CHAT_WINDOW_MESSAGES + self.chat_revealed_count())
    }

    pub fn show_earlier_messages(&mut self) {
        let count = self.chat_revealed_count() + CHAT_WINDOW_MESSAGES;
        self.chat.revealed = Some((self.active_thread_id().to_string(), count));
    }

    /// The end of the streaming answer. Only this much is copied and parsed per
    /// frame; the full buffer becomes the finished message.
    pub fn current_streaming_text(&self) -> String {
        if let Ok(t) = self.chat.turn.lock() {
            if let Ok(sc) = t.streamed_content.lock() {
                return stream_tail(&sc, STREAM_VIEW_BYTES);
            }
        }
        String::new()
    }

    pub fn current_streaming_thoughts(&self) -> String {
        if let Ok(t) = self.chat.turn.lock() {
            if let Ok(st) = t.streamed_thoughts.lock() {
                return stream_tail(&st, STREAM_VIEW_BYTES);
            }
        }
        String::new()
    }

    pub fn current_live_metrics(&self) -> (usize, f64, f64, Option<f64>) {
        if let Ok(t) = self.chat.turn.lock() {
            let tokens = t.live_tokens_count.lock().map(|c| *c).unwrap_or(0);
            let tps = t.live_tokens_per_sec.lock().map(|s| *s).unwrap_or(0.0);
            let elapsed = t.live_elapsed_secs.lock().map(|e| *e).unwrap_or(0.0);
            let mtp = t.live_mtp_rate.lock().ok().and_then(|m| *m);
            return (tokens, tps, elapsed, mtp);
        }
        (0, 0.0, 0.0, None)
    }

    pub fn start_edit_message(&mut self, idx: usize) {
        if idx < self.chat.messages.len() && self.chat.messages[idx].is_user {
            self.chat.editing_msg_idx = Some(idx);
            self.chat.edit_msg_input = self.chat.messages[idx].text.clone();
        }
    }

    pub fn cancel_edit_message(&mut self) {
        self.chat.editing_msg_idx = None;
        self.chat.edit_msg_input.clear();
    }

    pub fn save_and_resend_message(&mut self, idx: usize) {
        let new_text = self.chat.edit_msg_input.trim().to_string();
        if new_text.is_empty() || self.chat.thinking {
            return;
        }
        self.cancel_edit_message();
        if idx < self.chat.messages.len() {
            self.chat.messages.truncate(idx);
        }
        self.send_ai_prompt(&new_text);
    }

    pub fn toggle_message_thoughts(&mut self, idx: usize) {
        if self.chat.expanded_thoughts.contains(&idx) {
            self.chat.expanded_thoughts.remove(&idx);
        } else {
            self.chat.expanded_thoughts.insert(idx);
        }
    }

    pub fn toggle_live_thought(&mut self) {
        self.chat.live_thought_expanded = !self.chat.live_thought_expanded;
    }

    pub fn clear_chat(&mut self) {
        self.chat.messages.clear();
        self.status_message = "Chat history cleared.".to_string();
    }
}

impl Default for TrajectoryState {
    fn default() -> Self {
        Self {
            filter: String::new(),
            failures_only: false,
            expanded: std::collections::HashSet::new(),
        }
    }
}

impl ChatState {
    /// A fresh chat with one thread seeded from the restored `messages`.
    pub fn new(messages: Vec<ChatMessage>) -> Self {
        let initial_thread = AgentThread {
            id: "thread-1".to_string(),
            title: "Chat 1".to_string(),
            created_at: "Just now".to_string(),
            messages: messages.clone(),
            ..Default::default()
        };
        Self {
            composer: String::new(),
            messages,
            thinking: false,
            turn: Arc::new(Mutex::new(AiTurnState::default())),
            threads: vec![initial_thread],
            active_thread: 0,
            dirty: false,
            saved_at: None,
            history_query: String::new(),
            show_archived: false,
            slash_selected: 0,
            yolo: true,
            continuous: false,
            model_picker_open: false,
            mode_picker_open: false,
            expanded_thoughts: std::collections::HashSet::new(),
            live_thought_expanded: false,
            copied_msg_idx: None,
            revealed: None,
            editing_msg_idx: None,
            edit_msg_input: String::new(),
            thinking_start: None,
            current_thought: None,
            reasoning_active: false,
            proposals: Vec::new(),
        }
    }
}
