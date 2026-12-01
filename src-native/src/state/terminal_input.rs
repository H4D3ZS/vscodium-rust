use super::*;

impl HadesNativeState {
    pub(crate) fn clamp_caret(&mut self) {
        if self.terminal.input_caret > self.terminal.input.len() {
            self.terminal.input_caret = self.terminal.input.len();
        }
        while self.terminal.input_caret > 0
            && !self.terminal.input.is_char_boundary(self.terminal.input_caret)
        {
            self.terminal.input_caret -= 1;
        }
    }

    pub fn terminal_insert(&mut self, text: &str) {
        self.clamp_caret();
        let at = self.terminal.input_caret;
        self.terminal.input.insert_str(at, text);
        self.terminal.input_caret = at + text.len();
    }

    pub fn terminal_backspace(&mut self) {
        self.clamp_caret();
        if self.terminal.input_caret == 0 {
            return;
        }
        let mut prev = self.terminal.input_caret - 1;
        while prev > 0 && !self.terminal.input.is_char_boundary(prev) {
            prev -= 1;
        }
        self.terminal.input.replace_range(prev..self.terminal.input_caret, "");
        self.terminal.input_caret = prev;
    }

    pub fn terminal_delete(&mut self) {
        self.clamp_caret();
        let at = self.terminal.input_caret;
        if at >= self.terminal.input.len() {
            return;
        }
        let mut next = at + 1;
        while next < self.terminal.input.len() && !self.terminal.input.is_char_boundary(next) {
            next += 1;
        }
        self.terminal.input.replace_range(at..next, "");
    }

    pub fn terminal_caret_left(&mut self) {
        self.clamp_caret();
        if self.terminal.input_caret == 0 {
            return;
        }
        let mut prev = self.terminal.input_caret - 1;
        while prev > 0 && !self.terminal.input.is_char_boundary(prev) {
            prev -= 1;
        }
        self.terminal.input_caret = prev;
    }

    pub fn terminal_caret_right(&mut self) {
        self.clamp_caret();
        let len = self.terminal.input.len();
        if self.terminal.input_caret >= len {
            return;
        }
        let mut next = self.terminal.input_caret + 1;
        while next < len && !self.terminal.input.is_char_boundary(next) {
            next += 1;
        }
        self.terminal.input_caret = next;
    }

    pub fn terminal_caret_home(&mut self) {
        self.terminal.input_caret = 0;
    }

    pub fn terminal_caret_end(&mut self) {
        self.terminal.input_caret = self.terminal.input.len();
    }

    /// Ctrl-W: delete the word before the caret.
    pub fn terminal_delete_word_back(&mut self) {
        self.clamp_caret();
        let at = self.terminal.input_caret;
        if at == 0 {
            return;
        }
        let prefix = &self.terminal.input[..at];
        let trimmed_end = prefix.trim_end_matches(char::is_whitespace);
        let cut = trimmed_end
            .rfind(char::is_whitespace)
            .map(|i| i + 1)
            .unwrap_or(0);
        self.terminal.input.replace_range(cut..at, "");
        self.terminal.input_caret = cut;
    }

    /// Ctrl-U: delete from the caret back to the start of the line.
    pub fn terminal_kill_to_start(&mut self) {
        self.clamp_caret();
        let at = self.terminal.input_caret;
        self.terminal.input.replace_range(0..at, "");
        self.terminal.input_caret = 0;
    }

    /// Ctrl-K: delete from the caret to the end of the line.
    pub fn terminal_kill_to_end(&mut self) {
        self.clamp_caret();
        let at = self.terminal.input_caret;
        self.terminal.input.truncate(at);
    }
}
