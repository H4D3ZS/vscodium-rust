// Pure Rust Undo / Redo Transaction Manager for Monaco Editor Engine.
// Supports multi-operation transactions and intelligent typing coalescing.

use super::cursor::{CursorSet, Position, Selection};
use std::collections::VecDeque;

/// Text retained for undo per buffer. Large pastes and replace-all store whole
/// copies of the text, so a count limit alone does not bound memory.
const MAX_UNDO_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditOperation {
    pub start_pos: Position,
    pub end_pos: Position,
    pub inserted_text: String,
    pub deleted_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transaction {
    pub operations: Vec<EditOperation>,
    pub before_cursors: CursorSet,
    pub after_cursors: CursorSet,
    pub timestamp_ms: u64,
}

impl Transaction {
    /// Approximate heap and inline size, for the undo byte budget.
    fn bytes(&self) -> usize {
        let operations: usize = self
            .operations
            .iter()
            .map(|op| {
                std::mem::size_of::<EditOperation>() + op.inserted_text.len() + op.deleted_text.len()
            })
            .sum();
        let secondary =
            self.before_cursors.secondary.len() + self.after_cursors.secondary.len();
        std::mem::size_of::<Self>() + operations + secondary * std::mem::size_of::<Selection>()
    }
}

#[derive(Clone, Debug)]
pub struct UndoRedoManager {
    undo_stack: VecDeque<Transaction>,
    /// Only ever holds transactions moved off `undo_stack`, so the same budget
    /// bounds it.
    redo_stack: Vec<Transaction>,
    max_history: usize,
    max_bytes: usize,
    /// Sum of `Transaction::bytes` over `undo_stack`.
    undo_bytes: usize,
    coalesce_typing: bool,
}

impl Default for UndoRedoManager {
    fn default() -> Self {
        Self::new(500)
    }
}

impl UndoRedoManager {
    pub fn new(max_history: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            max_history,
            max_bytes: MAX_UNDO_BYTES,
            undo_bytes: 0,
            coalesce_typing: false,
        }
    }

    /// Evict the oldest transactions past either limit. The newest one is kept
    /// even if it alone exceeds the byte budget, so the last edit can be undone.
    fn trim(&mut self) {
        while self.undo_stack.len() > self.max_history
            || (self.undo_bytes > self.max_bytes && self.undo_stack.len() > 1)
        {
            if let Some(old) = self.undo_stack.pop_front() {
                self.undo_bytes -= old.bytes();
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn push_transaction(&mut self, tx: Transaction) {
        self.redo_stack.clear();
        if !std::mem::replace(&mut self.coalesce_typing, true) {
            self.record(tx);
            return;
        }

        // Coalesce continuous typing (single-char inserts) within 800ms
        if let Some(last) = self.undo_stack.back_mut() {
            if last.operations.len() == 1
                && tx.operations.len() == 1
                && last.operations[0].deleted_text.is_empty()
                && tx.operations[0].deleted_text.is_empty()
                && tx.operations[0].inserted_text.chars().count() == 1
                && !tx.operations[0].inserted_text.contains('\n')
                && tx.timestamp_ms.saturating_sub(last.timestamp_ms) < 800
                && tx.operations[0].start_pos == last.after_cursors.main_cursor()
            {
                last.operations[0]
                    .inserted_text
                    .push_str(&tx.operations[0].inserted_text);
                self.undo_bytes += tx.operations[0].inserted_text.len();
                last.after_cursors = tx.after_cursors;
                last.timestamp_ms = tx.timestamp_ms;
                self.trim();
                return;
            }
        }

        // Coalesce consecutive single-char deletions (backspace/delete runs) within 800ms
        if let Some(last) = self.undo_stack.back_mut() {
            let last_op = &last.operations[0];
            let tx_op = &tx.operations[0];
            let both_delete_singles = last.operations.len() == 1
                && tx.operations.len() == 1
                && last_op.inserted_text.is_empty()
                && tx_op.inserted_text.is_empty()
                && last_op.deleted_text.chars().count() == 1
                && tx_op.deleted_text.chars().count() == 1
                && !last_op.deleted_text.contains('\n')
                && !tx_op.deleted_text.contains('\n')
                && tx_op.end_pos == last_op.start_pos
                && tx.timestamp_ms.saturating_sub(last.timestamp_ms) < 800;
            if both_delete_singles {
                self.undo_bytes += tx_op.deleted_text.len();
                let mut merged = tx_op.deleted_text.clone();
                merged.push_str(&last_op.deleted_text);
                last.operations[0].start_pos = tx_op.start_pos;
                last.operations[0].deleted_text = merged;
                last.after_cursors = tx.after_cursors;
                last.timestamp_ms = tx.timestamp_ms;
                self.trim();
                return;
            }
        }

        self.record(tx);
    }

    pub(super) fn push_isolated_transaction(&mut self, tx: Transaction) {
        self.redo_stack.clear();
        self.coalesce_typing = false;
        self.record(tx);
    }

    fn record(&mut self, tx: Transaction) {
        self.undo_bytes += tx.bytes();
        self.undo_stack.push_back(tx);
        self.trim();
    }

    pub fn pop_undo(&mut self) -> Option<Transaction> {
        let tx = self.undo_stack.pop_back()?;
        self.coalesce_typing = false;
        self.undo_bytes -= tx.bytes();
        self.redo_stack.push(tx.clone());
        Some(tx)
    }

    pub fn pop_redo(&mut self) -> Option<Transaction> {
        let tx = self.redo_stack.pop()?;
        self.coalesce_typing = false;
        self.undo_bytes += tx.bytes();
        self.undo_stack.push_back(tx.clone());
        Some(tx)
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.undo_bytes = 0;
        self.coalesce_typing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::{CursorSet, Position, UndoRedoManager, Transaction, EditOperation};

    #[test]
    fn test_undo_redo_stack() {
        let mut mgr = UndoRedoManager::default();
        assert!(!mgr.can_undo());
        assert!(!mgr.can_redo());

        let tx = Transaction {
            operations: vec![EditOperation {
                start_pos: Position::new(0, 0),
                end_pos: Position::new(0, 0),
                inserted_text: "a".into(),
                deleted_text: "".into(),
            }],
            before_cursors: CursorSet::default(),
            after_cursors: CursorSet::new(Position::new(0, 1)),
            timestamp_ms: 1000,
        };

        mgr.push_transaction(tx);
        assert!(mgr.can_undo());
        assert!(!mgr.can_redo());

        let undone = mgr.pop_undo();
        assert!(undone.is_some());
        assert!(!mgr.can_undo());
        assert!(mgr.can_redo());

        let redone = mgr.pop_redo();
        assert!(redone.is_some());
        assert!(mgr.can_undo());
        assert!(!mgr.can_redo());
    }

    fn paste(text: String, at_ms: u64) -> Transaction {
        Transaction {
            operations: vec![EditOperation {
                start_pos: Position::new(0, 0),
                end_pos: Position::new(0, 0),
                inserted_text: text,
                deleted_text: String::new(),
            }],
            before_cursors: CursorSet::default(),
            after_cursors: CursorSet::new(Position::new(9, 9)),
            timestamp_ms: at_ms,
        }
    }

    #[test]
    fn history_is_capped_by_bytes_and_accounting_survives_undo_redo() {
        let mut mgr = UndoRedoManager::default();
        mgr.max_bytes = 10_000;
        for i in 0..10 {
            mgr.push_transaction(paste("x".repeat(4_000), i * 10_000));
        }
        assert_eq!(mgr.undo_stack.len(), 2);
        assert!(mgr.undo_bytes <= mgr.max_bytes);

        mgr.pop_undo().unwrap();
        mgr.pop_redo().unwrap();
        let expected: usize = mgr.undo_stack.iter().map(Transaction::bytes).sum();
        assert_eq!(mgr.undo_bytes, expected);

        // An oversized edit evicts everything else but stays undoable.
        mgr.push_transaction(paste("y".repeat(50_000), 200_000));
        assert_eq!(mgr.undo_stack.len(), 1);
        mgr.clear();
        assert_eq!(mgr.undo_bytes, 0);
    }
}
