// Pure Rust Predictive AI Ghost Text for Monaco Editor Engine.
// Displays inline faded autocomplete predictions like Cursor IDE and GitHub Copilot.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GhostText {
    pub text: String,
    pub row: usize,
    pub col: usize,
    pub is_active: bool,
}

impl GhostText {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, text: String, row: usize, col: usize) {
        self.text = text;
        self.row = row;
        self.col = col;
        self.is_active = !self.text.is_empty();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.is_active = false;
    }

    /// Split off the next word of the suggestion (Cmd/Ctrl-Right), returning
    /// `(piece, rest)`. A word is leading whitespace plus one run of identifier
    /// characters, or one punctuation character; newlines end a piece so a
    /// multi-line suggestion is accepted a line at a time.
    pub fn split_next_word(&self) -> Option<(String, String)> {
        if !self.is_active || self.text.is_empty() {
            return None;
        }
        let mut end = 0;
        let mut chars = self.text.char_indices().peekable();
        // Leading spaces/tabs (a newline is its own piece).
        while let Some(&(i, c)) = chars.peek() {
            if c == ' ' || c == '\t' {
                end = i + c.len_utf8();
                chars.next();
            } else {
                break;
            }
        }
        match chars.peek().copied() {
            Some((i, '\n')) if end == 0 => end = i + 1,
            Some((_, c)) if c.is_alphanumeric() || c == '_' => {
                while let Some(&(i, c)) = chars.peek() {
                    if c.is_alphanumeric() || c == '_' {
                        end = i + c.len_utf8();
                        chars.next();
                    } else {
                        break;
                    }
                }
            }
            Some((i, c)) if c != '\n' => end = i + c.len_utf8(),
            _ => {}
        }
        if end == 0 {
            return None;
        }
        let (piece, rest) = self.text.split_at(end);
        Some((piece.to_string(), rest.to_string()))
    }

    pub fn take(&mut self) -> Option<String> {
        if self.is_active && !self.text.is_empty() {
            let res = self.text.clone();
            self.clear();
            Some(res)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ghost(text: &str) -> GhostText {
        let mut g = GhostText::new();
        g.set(text.to_string(), 0, 0);
        g
    }

    #[test]
    fn words_are_peeled_off_one_at_a_time() {
        let g = ghost("foo_bar(baz)");
        assert_eq!(
            g.split_next_word(),
            Some(("foo_bar".into(), "(baz)".into()))
        );
        let g = ghost("(baz)");
        assert_eq!(g.split_next_word(), Some(("(".into(), "baz)".into())));
    }

    #[test]
    fn leading_whitespace_travels_with_the_word() {
        let g = ghost("  let x");
        assert_eq!(g.split_next_word(), Some(("  let".into(), " x".into())));
    }

    #[test]
    fn newline_ends_a_piece() {
        let g = ghost("\nnext");
        assert_eq!(g.split_next_word(), Some(("\n".into(), "next".into())));
        let g = ghost("a\nb");
        assert_eq!(g.split_next_word(), Some(("a".into(), "\nb".into())));
    }

    #[test]
    fn multibyte_words_split_on_char_boundaries() {
        let g = ghost("café au");
        assert_eq!(g.split_next_word(), Some(("café".into(), " au".into())));
    }

    #[test]
    fn inactive_or_empty_ghost_yields_nothing() {
        assert_eq!(GhostText::new().split_next_word(), None);
        let mut g = ghost("x");
        g.clear();
        assert_eq!(g.split_next_word(), None);
    }

    #[test]
    fn taking_everything_clears_it() {
        let mut g = ghost("abc");
        assert_eq!(g.take().as_deref(), Some("abc"));
        assert!(!g.is_active);
        assert_eq!(g.take(), None);
    }
}
