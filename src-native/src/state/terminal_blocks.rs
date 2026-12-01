use super::*;

impl HadesNativeState {
    pub fn push_terminal_block(&mut self, block: crate::domain::terminal::TerminalBlock) {
        self.terminal.blocks.push(block);
        self.trim_terminal_blocks();
    }

    pub(crate) fn trim_terminal_blocks(&mut self) {
        crate::domain::terminal::cap_blocks(
            &mut self.terminal.blocks,
            crate::domain::terminal::MAX_TERMINAL_BLOCKS,
            crate::domain::terminal::MAX_TERMINAL_BLOCK_BYTES,
        );
    }

    /// Kill anything still running, then drop every block.
    pub fn clear_terminal_blocks(&mut self) {
        self.kill_all_running_blocks();
        self.terminal.blocks.clear();
    }

    /// A block's full retained output, for copy and "ask the agent" actions.
    pub fn terminal_block_output(&self, block_id: &str) -> String {
        self.terminal.blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.lines.join("\n"))
            .unwrap_or_default()
    }

    pub fn terminal_history_prev(&mut self) {
        if self.terminal.history.is_empty() {
            return;
        }
        let next_idx = match self.terminal.history_idx {
            None => self.terminal.history.len().saturating_sub(1),
            Some(0) => 0,
            Some(i) => i.saturating_sub(1),
        };
        self.terminal.history_idx = Some(next_idx);
        if let Some(cmd) = self.terminal.history.get(next_idx).cloned() {
            self.set_terminal_input(cmd);
        }
    }

    pub fn terminal_history_next(&mut self) {
        if let Some(idx) = self.terminal.history_idx {
            if idx + 1 < self.terminal.history.len() {
                let next_idx = idx + 1;
                self.terminal.history_idx = Some(next_idx);
                if let Some(cmd) = self.terminal.history.get(next_idx).cloned() {
                    self.set_terminal_input(cmd);
                }
            } else {
                self.terminal.history_idx = None;
                self.set_terminal_input(String::new());
            }
        }
    }

    pub fn toggle_terminal_block_collapse(&mut self, block_id: &str) {
        if let Some(block) = self.terminal.blocks.iter_mut().find(|b| b.id == block_id) {
            block.collapsed = !block.collapsed;
        }
    }

    pub fn remove_terminal_block(&mut self, block_id: &str) {
        if self
            .terminal.blocks
            .iter()
            .any(|b| b.id == block_id && b.is_running)
        {
            crate::terminal_pty::warp_kill(block_id);
        }
        self.terminal.blocks.retain(|b| b.id != block_id);
    }

    pub fn filter_terminal_blocks(&self) -> Vec<&crate::domain::terminal::TerminalBlock> {
        let q = self.terminal.filter_query.trim().to_lowercase();
        if q.is_empty() {
            return self.terminal.blocks.iter().collect();
        }
        self.terminal.blocks
            .iter()
            .filter(|b| b.matches_filter(&q))
            .collect()
    }

    /// The id of the most recent block that is still running, if any.
    pub fn active_running_block_id(&self) -> Option<String> {
        self.terminal.blocks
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
        let mut payload = std::mem::take(&mut self.terminal.input);
        self.terminal.input_caret = 0;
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
        for b in &self.terminal.blocks {
            if b.is_running {
                crate::terminal_pty::warp_kill(&b.id);
            }
        }
    }
}
