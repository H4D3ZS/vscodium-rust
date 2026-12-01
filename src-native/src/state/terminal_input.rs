use super::*;

impl HadesNativeState {
    pub(crate) fn clamp_caret(&mut self) {
        if self.terminal_input_caret > self.terminal_input.len() {
            self.terminal_input_caret = self.terminal_input.len();
        }
        while self.terminal_input_caret > 0
            && !self.terminal_input.is_char_boundary(self.terminal_input_caret)
        {
            self.terminal_input_caret -= 1;
        }
    }

    pub fn terminal_insert(&mut self, text: &str) {
        self.clamp_caret();
        let at = self.terminal_input_caret;
        self.terminal_input.insert_str(at, text);
        self.terminal_input_caret = at + text.len();
    }

    pub fn terminal_backspace(&mut self) {
        self.clamp_caret();
        if self.terminal_input_caret == 0 {
            return;
        }
        let mut prev = self.terminal_input_caret - 1;
        while prev > 0 && !self.terminal_input.is_char_boundary(prev) {
            prev -= 1;
        }
        self.terminal_input.replace_range(prev..self.terminal_input_caret, "");
        self.terminal_input_caret = prev;
    }

    pub fn terminal_delete(&mut self) {
        self.clamp_caret();
        let at = self.terminal_input_caret;
        if at >= self.terminal_input.len() {
            return;
        }
        let mut next = at + 1;
        while next < self.terminal_input.len() && !self.terminal_input.is_char_boundary(next) {
            next += 1;
        }
        self.terminal_input.replace_range(at..next, "");
    }

    pub fn terminal_caret_left(&mut self) {
        self.clamp_caret();
        if self.terminal_input_caret == 0 {
            return;
        }
        let mut prev = self.terminal_input_caret - 1;
        while prev > 0 && !self.terminal_input.is_char_boundary(prev) {
            prev -= 1;
        }
        self.terminal_input_caret = prev;
    }

    pub fn terminal_caret_right(&mut self) {
        self.clamp_caret();
        let len = self.terminal_input.len();
        if self.terminal_input_caret >= len {
            return;
        }
        let mut next = self.terminal_input_caret + 1;
        while next < len && !self.terminal_input.is_char_boundary(next) {
            next += 1;
        }
        self.terminal_input_caret = next;
    }

    pub fn terminal_caret_home(&mut self) {
        self.terminal_input_caret = 0;
    }

    pub fn terminal_caret_end(&mut self) {
        self.terminal_input_caret = self.terminal_input.len();
    }

    /// Ctrl-W: delete the word before the caret.
    pub fn terminal_delete_word_back(&mut self) {
        self.clamp_caret();
        let at = self.terminal_input_caret;
        if at == 0 {
            return;
        }
        let prefix = &self.terminal_input[..at];
        let trimmed_end = prefix.trim_end_matches(char::is_whitespace);
        let cut = trimmed_end
            .rfind(char::is_whitespace)
            .map(|i| i + 1)
            .unwrap_or(0);
        self.terminal_input.replace_range(cut..at, "");
        self.terminal_input_caret = cut;
    }

    /// Ctrl-U: delete from the caret back to the start of the line.
    pub fn terminal_kill_to_start(&mut self) {
        self.clamp_caret();
        let at = self.terminal_input_caret;
        self.terminal_input.replace_range(0..at, "");
        self.terminal_input_caret = 0;
    }

    /// Ctrl-K: delete from the caret to the end of the line.
    pub fn terminal_kill_to_end(&mut self) {
        self.clamp_caret();
        let at = self.terminal_input_caret;
        self.terminal_input.truncate(at);
    }
}
