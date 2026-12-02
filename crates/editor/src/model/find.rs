use super::{EditOperation, MonacoModel, Selection, Transaction};
use crate::find_replace::FindEdit;

impl MonacoModel {
    pub fn select_find_match(&mut self, selection: Selection, visible_lines: usize) {
        let row = selection.active.row;
        for scope in &mut self.folding.ranges {
            if scope.start_row < row && row <= scope.end_row {
                scope.is_collapsed = false;
            }
        }
        self.set_cursor(row, selection.active.col);
        self.cursors.primary = selection;
        self.ensure_cursor_visible(visible_lines);
    }

    /// Commit a Find replacement as one undo step. Replace uses the end of the
    /// new text as its caret; Replace All keeps the old caret in bounds.
    pub fn apply_find_edit(&mut self, edit: FindEdit, move_caret: bool) -> bool {
        let start = edit.range.start();
        let end = edit.range.end();
        let from = self.buffer.position_to_offset(start.row, start.col);
        let to = self.buffer.position_to_offset(end.row, end.col);
        let old = &self.buffer.text()[from..to];
        if old == edit.text {
            return false;
        }

        let deleted_text = old.to_owned();
        let before_cursors = self.cursors.clone();
        self.buffer.delete(from, to - from);
        self.buffer.insert(from, &edit.text);
        let (row, col) = if move_caret {
            self.buffer.offset_to_position(from + edit.text.len())
        } else {
            let row = self.cursor_row().min(self.buffer.line_count() - 1);
            (row, self.cursor_col().min(self.buffer.line_len(row)))
        };
        self.set_cursor(row, col);
        self.snippet_session = None;
        self.history.push_isolated_transaction(Transaction {
            operations: vec![EditOperation {
                start_pos: start,
                end_pos: end,
                inserted_text: edit.text,
                deleted_text,
            }],
            before_cursors,
            after_cursors: self.cursors.clone(),
            timestamp_ms: chrono::Local::now().timestamp_millis() as u64,
        });
        self.folding.compute_from_lines(self.buffer.lines());
        if self.wrap.enabled {
            self.wrap.recompute(self.buffer.lines());
        }
        self.recompute_inlays_and_lenses();
        true
    }
}
