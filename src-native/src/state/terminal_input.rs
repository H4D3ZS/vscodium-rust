use super::*;

impl TerminalState {
    pub(crate) fn clamp_caret(&mut self) {
        if self.input_caret > self.input.len() {
            self.input_caret = self.input.len();
        }
        while self.input_caret > 0
            && !self.input.is_char_boundary(self.input_caret)
        {
            self.input_caret -= 1;
        }
    }

    pub fn insert(&mut self, text: &str) {
        self.clamp_caret();
        let at = self.input_caret;
        self.input.insert_str(at, text);
        self.input_caret = at + text.len();
    }

    pub fn backspace(&mut self) {
        self.clamp_caret();
        if self.input_caret == 0 {
            return;
        }
        let mut prev = self.input_caret - 1;
        while prev > 0 && !self.input.is_char_boundary(prev) {
            prev -= 1;
        }
        self.input.replace_range(prev..self.input_caret, "");
        self.input_caret = prev;
    }

    pub fn delete(&mut self) {
        self.clamp_caret();
        let at = self.input_caret;
        if at >= self.input.len() {
            return;
        }
        let mut next = at + 1;
        while next < self.input.len() && !self.input.is_char_boundary(next) {
            next += 1;
        }
        self.input.replace_range(at..next, "");
    }

    pub fn caret_left(&mut self) {
        self.clamp_caret();
        if self.input_caret == 0 {
            return;
        }
        let mut prev = self.input_caret - 1;
        while prev > 0 && !self.input.is_char_boundary(prev) {
            prev -= 1;
        }
        self.input_caret = prev;
    }

    pub fn caret_right(&mut self) {
        self.clamp_caret();
        let len = self.input.len();
        if self.input_caret >= len {
            return;
        }
        let mut next = self.input_caret + 1;
        while next < len && !self.input.is_char_boundary(next) {
            next += 1;
        }
        self.input_caret = next;
    }

    pub fn caret_home(&mut self) {
        self.input_caret = 0;
    }

    pub fn caret_end(&mut self) {
        self.input_caret = self.input.len();
    }

    /// Ctrl-W: delete the word before the caret.
    pub fn delete_word_back(&mut self) {
        self.clamp_caret();
        let at = self.input_caret;
        if at == 0 {
            return;
        }
        let prefix = &self.input[..at];
        let trimmed_end = prefix.trim_end_matches(char::is_whitespace);
        let cut = trimmed_end
            .rfind(char::is_whitespace)
            .map(|i| i + 1)
            .unwrap_or(0);
        self.input.replace_range(cut..at, "");
        self.input_caret = cut;
    }

    /// Ctrl-U: delete from the caret back to the start of the line.
    pub fn kill_to_start(&mut self) {
        self.clamp_caret();
        let at = self.input_caret;
        self.input.replace_range(0..at, "");
        self.input_caret = 0;
    }

    /// Ctrl-K: delete from the caret to the end of the line.
    pub fn kill_to_end(&mut self) {
        self.clamp_caret();
        let at = self.input_caret;
        self.input.truncate(at);
    }

    pub fn write_char(&mut self, ch: char) {
        let mut b = [0u8; 4];
        self.insert(ch.encode_utf8(&mut b));
    }

    pub fn delete_char(&mut self) {
        self.backspace();
    }

    /// Replace the whole prompt line and park the caret at the end. Used by
    /// history recall, suggestions and quick-command pills.
    pub fn set_input(&mut self, s: String) {
        self.input = s;
        self.input_caret = self.input.len();
    }
}
