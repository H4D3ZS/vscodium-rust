use super::*;

#[derive(Clone)]
pub struct FindState {
    // Editor Find Bar
    pub(crate) open: bool,
    pub(crate) query: String,
    pub(crate) match_count: usize,
    pub(crate) case_sensitive: bool,
    pub(crate) regex: bool,
    pub(crate) whole_word: bool,
    pub(crate) replace: String,
    pub(crate) replace_mode: bool,
}

impl HadesNativeState {
    pub fn toggle_find_bar(&mut self) {
        self.find.open = !self.find.open;
        if self.find.open {
            self.update_find_matches();
        }
    }

    pub fn update_find_matches(&mut self) {
        if self.find.query.is_empty() {
            self.find.match_count = 0;
            return;
        }

        if let Some(tab) = self.active_tab() {
            let options = crate::editor::engine::find_replace::FindOptions {
                case_sensitive: self.find.case_sensitive,
                whole_word: self.find.whole_word,
                is_regex: self.find.regex,
            };
            let matches = crate::editor::engine::find_replace::FindReplaceEngine::find_all(
                &tab.lines,
                &self.find.query,
                &options,
            );
            self.find.match_count = matches.len();
        } else {
            self.find.match_count = 0;
        }
    }

    pub fn find_next(&mut self) {
        let (query, options, cursor_pos) = match self.active_tab() {
            Some(t) => (
                self.find.query.clone(),
                crate::editor::engine::find_replace::FindOptions {
                    case_sensitive: self.find.case_sensitive,
                    whole_word: self.find.whole_word,
                    is_regex: self.find.regex,
                },
                (t.cursor_row, t.cursor_col),
            ),
            None => return,
        };

        if let Some(tab) = self.active_tab_mut() {
            if let Some(m) = crate::editor::engine::find_replace::FindReplaceEngine::find_next(
                &tab.lines,
                &query,
                &options,
                cursor_pos.0,
                cursor_pos.1,
            ) {
                tab.cursor_row = m.row;
                tab.cursor_col = m.end_col;
                tab.model.set_cursor(m.row, m.end_col);
                if m.row < tab.scroll_row || m.row >= tab.scroll_row + 45 {
                    tab.scroll_row = m.row.saturating_sub(10);
                }
            }
        }
    }

    pub fn find_prev(&mut self) {
        let (query, options, cursor_pos) = match self.active_tab() {
            Some(t) => (
                self.find.query.clone(),
                crate::editor::engine::find_replace::FindOptions {
                    case_sensitive: self.find.case_sensitive,
                    whole_word: self.find.whole_word,
                    is_regex: self.find.regex,
                },
                (t.cursor_row, t.cursor_col),
            ),
            None => return,
        };

        if let Some(tab) = self.active_tab_mut() {
            if let Some(m) = crate::editor::engine::find_replace::FindReplaceEngine::find_prev(
                &tab.lines,
                &query,
                &options,
                cursor_pos.0,
                cursor_pos.1,
            ) {
                tab.cursor_row = m.row;
                tab.cursor_col = m.end_col;
                tab.model.set_cursor(m.row, m.end_col);
                if m.row < tab.scroll_row || m.row >= tab.scroll_row + 45 {
                    tab.scroll_row = m.row.saturating_sub(10);
                }
            }
        }
    }

    pub fn replace_next(&mut self) {
        let (query, repl, options, cursor_pos) = match self.active_tab() {
            Some(t) => (
                self.find.query.clone(),
                self.find.replace.clone(),
                crate::editor::engine::find_replace::FindOptions {
                    case_sensitive: self.find.case_sensitive,
                    whole_word: self.find.whole_word,
                    is_regex: self.find.regex,
                },
                (t.cursor_row, t.cursor_col),
            ),
            None => return,
        };

        if let Some(tab) = self.active_tab_mut() {
            if let Some(m) = crate::editor::engine::find_replace::FindReplaceEngine::find_next(
                &tab.lines,
                &query,
                &options,
                cursor_pos.0,
                cursor_pos.1.saturating_sub(1),
            ) {
                if crate::editor::engine::find_replace::FindReplaceEngine::replace_one(
                    &mut tab.lines,
                    &query,
                    &repl,
                    &options,
                    &m,
                ) {
                    tab.dirty = true;
                    tab.cursor_row = m.row;
                    tab.cursor_col = m.start_col + repl.len();
                    tab.model.set_cursor(tab.cursor_row, tab.cursor_col);
                    tab.model.recompute_inlays_and_lenses();
                }
            }
        }
        self.update_find_matches();
    }

    pub fn replace_all(&mut self) {
        let (query, repl, options) = (
            self.find.query.clone(),
            self.find.replace.clone(),
            crate::editor::engine::find_replace::FindOptions {
                case_sensitive: self.find.case_sensitive,
                whole_word: self.find.whole_word,
                is_regex: self.find.regex,
            },
        );

        if let Some(tab) = self.active_tab_mut() {
            let replaced_count =
                crate::editor::engine::find_replace::FindReplaceEngine::replace_all(
                    &mut tab.lines,
                    &query,
                    &repl,
                    &options,
                );
            if replaced_count > 0 {
                tab.dirty = true;
                tab.model.recompute_inlays_and_lenses();
                self.toast_manager
                    .push_success(&format!("Replaced {replaced_count} occurrences"));
            }
        }
        self.update_find_matches();
    }
}
