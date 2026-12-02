use super::*;

impl HadesNativeState {
    /// Threads to draw, newest first, pinned on top. Scoped to the current
    /// workspace when one is open — a conversation about another project is
    /// noise here — plus anything not tagged with a workspace yet.
    pub fn visible_threads(&self) -> Vec<(usize, &AgentThread)> {
        let root = (self.workspace.is_open && self.workspace.root.is_dir())
            .then(|| self.workspace.root.clone());
        let mut rows: Vec<(usize, &AgentThread)> = self
            .chat
            .threads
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
            b.pinned
                .cmp(&a.pinned)
                .then(b.updated_at.cmp(&a.updated_at))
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
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let stem = stem.trim_matches('-').to_string();
        let name = if stem.is_empty() {
            "conversation".to_string()
        } else {
            stem
        };
        let dir = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let path = dir.join(format!("{name}.md"));
        match std::fs::write(&path, md) {
            Ok(()) => self
                .toast_manager
                .push_success(&format!("Exported to {}", path.display())),
            Err(e) => self
                .toast_manager
                .push_error(&format!("Export failed: {e}")),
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
        self.chat.close_pickers();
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
            self.chat.close_pickers();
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
        self.chat
            .threads
            .get(self.chat.active_thread)
            .map(|t| t.id.as_str())
            .unwrap_or_default()
    }
}
