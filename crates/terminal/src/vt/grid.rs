use super::{Cell, Color};

pub(super) fn resized_grid(
    grid: &[Cell],
    (old_rows, old_cols): (usize, usize),
    (rows, cols): (usize, usize),
    first: usize,
) -> Vec<Cell> {
    let mut next = vec![Cell::default(); rows * cols];
    let width = cols.min(old_cols);
    for row in 0..rows.min(old_rows - first) {
        let from = (first + row) * old_cols;
        let to = row * cols;
        next[to..to + width].copy_from_slice(&grid[from..from + width]);
        if next[to + width - 1].is_wide() {
            next[to + width - 1] = Cell::default();
        }
    }
    next
}

/// Clear the half of a wide cell left behind by an erase, shift or resize.
pub(super) fn repair_wide_cells(row: &mut [Cell]) {
    for col in 0..row.len() {
        let cell = row[col];
        let has_leader = col > 0 && row[col - 1].is_wide();
        let has_follower = row.get(col + 1).is_some_and(Cell::is_wide_continuation);
        if (cell.is_wide() && !has_follower) || (cell.is_wide_continuation() && !has_leader) {
            row[col] = Cell {
                ch: ' ',
                width: 1,
                ..cell
            };
        }
    }
}

/// Rows displaced by a shrink. Empty space below the cursor can be discarded
/// without moving the live prompt into history.
pub(super) fn displaced_rows(grid: &[Cell], cols: usize, cursor_row: usize, rows: usize) -> usize {
    let used = grid
        .chunks_exact(cols)
        .rposition(|row| {
            row.iter()
                .any(|cell| cell.ch != ' ' || cell.bg != Color::Default)
        })
        .map_or(0, |row| row + 1);
    used.max(cursor_row + 1).saturating_sub(rows)
}
