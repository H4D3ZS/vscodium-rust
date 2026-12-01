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
        let res = self.lang.multi_cursor.toggle_highlights();
        self.status_message = format!(
            "Word Occurrence Highlights: {}",
            if res { "On" } else { "Off" }
        );
        res
    }
}
