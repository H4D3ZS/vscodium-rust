use super::*;

impl TerminalState {
    /// Record a command for recall, skipping an immediate repeat. Bounded so a
    /// 24/7 session can't grow it forever.
    pub(crate) fn remember_command(&mut self, cmd: &str) {
        if self.history.last().map(|s| s.as_str()) != Some(cmd) {
            self.history.push(cmd.to_string());
            if self.history.len() > 1000 {
                let excess = self.history.len() - 1000;
                self.history.drain(0..excess);
            }
        }
        self.history_idx = None;
    }

    pub fn push_block(&mut self, block: crate::domain::terminal::TerminalBlock) {
        self.blocks.push(block);
        self.trim_blocks();
    }

    pub(crate) fn trim_blocks(&mut self) {
        crate::domain::terminal::cap_blocks(
            &mut self.blocks,
            crate::domain::terminal::MAX_TERMINAL_BLOCKS,
            crate::domain::terminal::MAX_TERMINAL_BLOCK_BYTES,
        );
    }

    /// Kill anything still running, then drop every block.
    pub fn clear_blocks(&mut self) {
        self.kill_all_running_blocks();
        self.blocks.clear();
    }

    /// A block's full retained output, for copy and "ask the agent" actions.
    pub fn block_output(&self, block_id: &str) -> String {
        self.blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.lines.join("\n"))
            .unwrap_or_default()
    }

    pub fn history_prev(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let next_idx = match self.history_idx {
            None => self.history.len().saturating_sub(1),
            Some(0) => 0,
            Some(i) => i.saturating_sub(1),
        };
        self.history_idx = Some(next_idx);
        if let Some(cmd) = self.history.get(next_idx).cloned() {
            self.set_input(cmd);
        }
    }

    pub fn history_next(&mut self) {
        if let Some(idx) = self.history_idx {
            if idx + 1 < self.history.len() {
                let next_idx = idx + 1;
                self.history_idx = Some(next_idx);
                if let Some(cmd) = self.history.get(next_idx).cloned() {
                    self.set_input(cmd);
                }
            } else {
                self.history_idx = None;
                self.set_input(String::new());
            }
        }
    }

    pub fn toggle_block_collapse(&mut self, block_id: &str) {
        if let Some(block) = self.blocks.iter_mut().find(|b| b.id == block_id) {
            block.collapsed = !block.collapsed;
        }
    }

    pub fn remove_block(&mut self, block_id: &str) {
        if self
            .blocks
            .iter()
            .any(|b| b.id == block_id && b.is_running)
        {
            crate::terminal_pty::warp_kill(block_id);
        }
        self.blocks.retain(|b| b.id != block_id);
    }

    pub fn filter_blocks(&self) -> Vec<&crate::domain::terminal::TerminalBlock> {
        let q = self.filter_query.trim().to_lowercase();
        if q.is_empty() {
            return self.blocks.iter().collect();
        }
        self.blocks
            .iter()
            .filter(|b| b.matches_filter(&q))
            .collect()
    }

    /// The id of the most recent block that is still running, if any.
    pub fn active_running_block_id(&self) -> Option<String> {
        self.blocks
            .iter()
            .rev()
            .find(|b| b.is_running)
            .map(|b| b.id.clone())
    }

    /// Send the current prompt line to the running block's stdin (answering an
    /// interactive prompt), terminated by a newline. Returns true if a running
    /// block consumed it.
    pub fn send_input_to_running_block(&mut self) -> bool {
        let Some(id) = self.active_running_block_id() else {
            return false;
        };
        let mut payload = std::mem::take(&mut self.input);
        self.input_caret = 0;
        payload.push('\n');
        crate::terminal_pty::warp_write_stdin(&id, payload.as_bytes());
        true
    }

    /// Ctrl-C in Warp mode: interrupt the running block if there is one.
    /// Returns true if an interrupt was sent.
    pub fn interrupt_running_block(&mut self) -> bool {
        if let Some(id) = self.active_running_block_id() {
            crate::terminal_pty::warp_interrupt(&id);
            true
        } else {
            false
        }
    }

    /// Forcibly kill a running block's process (Stop button).
    pub fn kill_running_block(&mut self, id: &str) {
        crate::terminal_pty::warp_kill(id);
    }

    /// Kill every still-running block's process. Used before clearing blocks so
    /// nothing is left running headless in the background.
    pub fn kill_all_running_blocks(&mut self) {
        for b in &self.blocks {
            if b.is_running {
                crate::terminal_pty::warp_kill(&b.id);
            }
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.input.clear();
        self.active_prompt.clear();
        if let Some(pty) = self.active_pty() {
            pty.clear();
        }
    }

    pub fn active_pty(&self) -> Option<Arc<crate::terminal_pty::NativePtySession>> {
        self.sessions
            .get(self.active_idx)
            .cloned()
            .or_else(|| self.pty.clone())
    }

    pub fn kill_idx(&mut self, idx: usize) {
        if self.sessions.len() > 1 && idx < self.sessions.len() {
            self.sessions.remove(idx);
            if self.active_idx >= self.sessions.len() {
                self.active_idx = self.sessions.len().saturating_sub(1);
            }
            self.pty = self
                .sessions
                .get(self.active_idx)
                .cloned();
            self.lines.clear();
            self.synced_revision = 0;
        } else if let Some(sess) = self.sessions.first() {
            sess.clear();
            self.lines.clear();
        }
    }

    pub fn select(&mut self, idx: usize) {
        if idx < self.sessions.len() {
            self.active_idx = idx;
            self.pty = Some(self.sessions[idx].clone());
            self.lines.clear();
            self.synced_revision = 0;
        }
    }

    /// Apply background command output: live snapshots, then final output and
    /// `Finish`, which marks a block done.
    pub(crate) fn apply_warp_events(&mut self) {
        use crate::domain::terminal::WarpEvent;
        let events = crate::terminal_pty::drain_warp_events();
        if events.is_empty() {
            return;
        }
        for ev in events {
            match ev {
                WarpEvent::Output { id, lines } => {
                    if let Some(block) = self.blocks.iter_mut().find(|b| b.id == id) {
                        block.lines = lines;
                    }
                }
                WarpEvent::Finish { id, duration_ms, exit_code } => {
                    if let Some(block) = self.blocks.iter_mut().find(|b| b.id == id) {
                        block.duration_ms = Some(duration_ms);
                        block.exit_code = Some(exit_code);
                        block.is_running = false;
                    }
                }
            }
        }
        self.trim_blocks();
    }

    pub fn kill_active(&mut self) {
        let idx = self.active_idx;
        self.kill_idx(idx);
    }
}
