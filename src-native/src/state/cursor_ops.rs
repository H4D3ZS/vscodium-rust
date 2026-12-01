use super::*;

impl HadesNativeState {
    pub fn add_cursor_above(&mut self) {
        if let Some(tab) = self.active_tab_mut() {
            tab.add_cursor_above();
            let count = tab.model.cursors.all_selections().len();
            self.status_message = format!("Multi-Cursor: {} selections", count);
        }
    }

    pub fn add_cursor_below(&mut self) {
        if let Some(tab) = self.active_tab_mut() {
            tab.add_cursor_below();
            let count = tab.model.cursors.all_selections().len();
            self.status_message = format!("Multi-Cursor: {} selections", count);
        }
    }

    pub fn add_next_occurrence(&mut self) -> bool {
        if let Some(tab) = self.active_tab_mut() {
            let res = tab.add_next_occurrence();
            if res {
                let count = tab.model.cursors.all_selections().len();
                self.status_message = format!("Multi-Cursor: {} selections", count);
            }
            res
        } else {
            false
        }
    }

    pub fn select_all_occurrences(&mut self) -> usize {
        if let Some(tab) = self.active_tab_mut() {
            let count = tab.select_all_occurrences();
            if count > 0 {
                self.status_message = format!("Selected all {} occurrences", count);
            }
            count
        } else {
            0
        }
    }

    /// Text currently selected in the active tab, if any.
    pub fn selected_text(&mut self) -> Option<String> {
        self.active_tab_mut().and_then(|t| t.selected_text())
    }

    /// Delete the active tab's selection, returning the removed text.
    pub fn cut_selection(&mut self) -> Option<String> {
        self.active_tab_mut().and_then(|t| t.cut_selection())
    }

    pub fn select_all(&mut self) {
        if let Some(tab) = self.active_tab_mut() {
            tab.select_all();
        }
    }

    pub fn cursor_undo(&mut self) -> bool {
        if let Some(tab) = self.active_tab_mut() {
            let res = tab.cursor_undo();
            if res {
                let count = tab.model.cursors.all_selections().len();
                self.status_message = format!("Multi-Cursor: {} selections", count);
            }
            res
        } else {
            false
        }
    }

    pub fn toggle_word_highlight(&mut self) -> bool {
        let res = self.multi_cursor.toggle_highlights();
        self.status_message = format!(
            "Word Occurrence Highlights: {}",
            if res { "On" } else { "Off" }
        );
        res
    }

    pub fn toggle_find_bar(&mut self) {
        self.find_bar_open = !self.find_bar_open;
        if self.find_bar_open {
            self.update_find_matches();
        }
    }

    pub fn update_find_matches(&mut self) {
        if self.find_query.is_empty() {
            self.find_match_count = 0;
            return;
        }

        if let Some(tab) = self.active_tab() {
            let options = crate::editor::engine::find_replace::FindOptions {
                case_sensitive: self.find_case_sensitive,
                whole_word: self.find_whole_word,
                is_regex: self.find_regex,
            };
            let matches = crate::editor::engine::find_replace::FindReplaceEngine::find_all(
                &tab.lines,
                &self.find_query,
                &options,
            );
            self.find_match_count = matches.len();
        } else {
            self.find_match_count = 0;
        }
    }

    pub fn find_next(&mut self) {
        let (query, options, cursor_pos) = match self.active_tab() {
            Some(t) => (
                self.find_query.clone(),
                crate::editor::engine::find_replace::FindOptions {
                    case_sensitive: self.find_case_sensitive,
                    whole_word: self.find_whole_word,
                    is_regex: self.find_regex,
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
                self.find_query.clone(),
                crate::editor::engine::find_replace::FindOptions {
                    case_sensitive: self.find_case_sensitive,
                    whole_word: self.find_whole_word,
                    is_regex: self.find_regex,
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
                self.find_query.clone(),
                self.replace_query.clone(),
                crate::editor::engine::find_replace::FindOptions {
                    case_sensitive: self.find_case_sensitive,
                    whole_word: self.find_whole_word,
                    is_regex: self.find_regex,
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
            self.find_query.clone(),
            self.replace_query.clone(),
            crate::editor::engine::find_replace::FindOptions {
                case_sensitive: self.find_case_sensitive,
                whole_word: self.find_whole_word,
                is_regex: self.find_regex,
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
