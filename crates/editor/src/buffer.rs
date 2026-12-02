// Pure Rust Piece Table Text Buffer for Monaco Editor Engine.
// Provides ultra-fast arbitrary text insertion and deletion,
// line-index caching, and fast offset-to-position mapping.

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DocumentRevision(u64);

impl DocumentRevision {
    fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferSource {
    Original,
    Add,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub source: BufferSource,
    pub start: usize,
    pub length: usize,
    pub line_feeds: usize,
}

/// The rows replaced by one mutation, in the old and new snapshots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineEdit {
    pub old_rows: Range<usize>,
    pub new_rows: Range<usize>,
}

#[derive(Clone, Debug)]
pub struct PieceTable {
    revision: DocumentRevision,
    original: String,
    add: String,
    pieces: Vec<Piece>,
    cached_text: Option<String>,
    line_cache: Option<Vec<String>>,
    line_offsets: Option<Vec<(usize, usize)>>,
    line_edit: Option<(DocumentRevision, LineEdit)>,
}

impl PieceTable {
    pub fn new(content: String) -> Self {
        let line_feeds = content.chars().filter(|&c| c == '\n').count();
        let len = content.len();

        let pieces = if len > 0 {
            vec![Piece {
                source: BufferSource::Original,
                start: 0,
                length: len,
                line_feeds,
            }]
        } else {
            Vec::new()
        };

        let mut pt = Self {
            revision: DocumentRevision::next(),
            original: content,
            add: String::new(),
            pieces,
            cached_text: None,
            line_cache: None,
            line_offsets: None,
            line_edit: None,
        };
        pt.rebuild_cache();
        pt
    }

    pub fn empty() -> Self {
        Self::new(String::new())
    }

    /// Identifies the current text snapshot, even across cloned or reopened buffers.
    pub fn revision(&self) -> DocumentRevision {
        self.revision
    }

    /// A delta is valid only for the snapshot immediately before this edit.
    pub fn line_edit_since(&self, revision: DocumentRevision) -> Option<&LineEdit> {
        self.line_edit
            .as_ref()
            .filter(|(before, _)| *before == revision)
            .map(|(_, edit)| edit)
    }

    pub fn len(&self) -> usize {
        self.pieces.iter().map(|p| p.length).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn line_count(&self) -> usize {
        if let Some(ref lines) = self.line_cache {
            lines.len().max(1)
        } else {
            let lf: usize = self.pieces.iter().map(|p| p.line_feeds).sum();
            (lf + 1).max(1)
        }
    }

    pub fn text(&mut self) -> &str {
        if self.cached_text.is_none() {
            self.rebuild_cache();
        }
        self.cached_text.as_deref().unwrap_or("")
    }

    pub fn lines(&mut self) -> &[String] {
        if self.line_cache.is_none() {
            self.rebuild_cache();
        }
        self.line_cache.as_deref().unwrap_or(&[])
    }

    pub fn line(&mut self, row: usize) -> &str {
        let lines = self.lines();
        lines.get(row).map(|s| s.as_str()).unwrap_or("")
    }

    /// Zero-copy immutable slice access to a line without requiring mutable borrow.
    pub fn line_slice(&self, row: usize) -> &str {
        if let (Some(text), Some(offsets)) = (&self.cached_text, &self.line_offsets) {
            if let Some(&(start, end)) = offsets.get(row) {
                return &text[start..end];
            }
        }
        ""
    }

    pub fn line_len(&mut self, row: usize) -> usize {
        self.line(row).chars().count()
    }

    fn rebuild_cache(&mut self) {
        let mut full = String::with_capacity(self.len());
        for p in &self.pieces {
            let src = match p.source {
                BufferSource::Original => &self.original[p.start..p.start + p.length],
                BufferSource::Add => &self.add[p.start..p.start + p.length],
            };
            full.push_str(src);
        }

        let mut line_offsets = Vec::new();
        let mut start = 0;
        for (idx, byte) in full.as_bytes().iter().enumerate() {
            if *byte == b'\n' {
                line_offsets.push((start, idx));
                start = idx + 1;
            }
        }
        line_offsets.push((start, full.len()));

        let lines: Vec<String> = if full.is_empty() {
            vec![String::new()]
        } else {
            full.split('\n').map(|s| s.to_string()).collect()
        };

        self.cached_text = Some(full);
        self.line_cache = Some(lines);
        self.line_offsets = Some(line_offsets);
        self.compact_if_wasteful();
    }

    fn update_cache(&mut self, removed: Range<usize>, inserted: &str) {
        let before = self.revision;
        self.revision = DocumentRevision::next();
        self.line_edit = None;
        let (Some(text), Some(lines), Some(offsets)) = (
            &mut self.cached_text,
            &mut self.line_cache,
            &mut self.line_offsets,
        ) else {
            self.rebuild_cache();
            return;
        };
        let first = row_at_offset(offsets, removed.start);
        let last = row_at_offset(offsets, removed.end);
        let start = offsets[first].0;
        let removed_len = removed.len();
        let end = offsets[last].1 - removed_len + inserted.len();
        text.replace_range(removed, inserted);

        let replacement = &text[start..end];
        let mut next_start = start;
        let replacement_offsets: Vec<_> = replacement
            .split('\n')
            .map(|line| {
                let bounds = (next_start, next_start + line.len());
                next_start = bounds.1 + 1;
                bounds
            })
            .collect();
        if removed_len != inserted.len() {
            for (start, end) in &mut offsets[last + 1..] {
                *start = *start - removed_len + inserted.len();
                *end = *end - removed_len + inserted.len();
            }
        }
        let new_rows = first..first + replacement_offsets.len();
        offsets.splice(first..=last, replacement_offsets);
        lines.splice(first..=last, replacement.split('\n').map(str::to_owned));
        self.line_edit = Some((
            before,
            LineEdit {
                old_rows: first..last + 1,
                new_rows,
            },
        ));
        self.compact_if_wasteful();
    }

    /// The add buffer is append-only, so whole-document rewrites (paste,
    /// replace-all, format-on-save) would otherwise retain every past version.
    /// Once the backing stores exceed twice the live text (plus slack), fold
    /// the current text into a fresh `original`. Amortised O(1) per edit.
    fn compact_if_wasteful(&mut self) {
        const SLACK: usize = 64 * 1024;
        let live = self.cached_text.as_ref().map_or(0, String::len);
        if self.original.len() + self.add.len() <= live * 2 + SLACK {
            return;
        }
        let text = self.cached_text.clone().unwrap_or_default();
        let line_feeds = self.pieces.iter().map(|p| p.line_feeds).sum();
        self.pieces = if text.is_empty() {
            Vec::new()
        } else {
            vec![Piece {
                source: BufferSource::Original,
                start: 0,
                length: text.len(),
                line_feeds,
            }]
        };
        self.original = text;
        self.add = String::new();
    }

    pub fn insert(&mut self, offset: usize, text: &str) {
        if text.is_empty() {
            return;
        }

        let offset = offset.min(self.len());
        let add_start = self.add.len();
        self.add.push_str(text);
        let add_len = text.len();
        let add_lf = text.chars().filter(|&c| c == '\n').count();

        let new_piece = Piece {
            source: BufferSource::Add,
            start: add_start,
            length: add_len,
            line_feeds: add_lf,
        };

        if self.pieces.is_empty() {
            self.pieces.push(new_piece);
            self.update_cache(0..0, text);
            return;
        }

        let mut curr_offset = 0;
        let mut target_piece_idx = self.pieces.len();
        let mut offset_in_piece = 0;

        for (idx, p) in self.pieces.iter().enumerate() {
            if offset <= curr_offset + p.length {
                target_piece_idx = idx;
                offset_in_piece = offset - curr_offset;
                break;
            }
            curr_offset += p.length;
        }

        if target_piece_idx >= self.pieces.len() {
            // Append at the end
            self.pieces.push(new_piece);
        } else if offset_in_piece == 0 {
            // Insert before target piece
            self.pieces.insert(target_piece_idx, new_piece);
        } else if offset_in_piece == self.pieces[target_piece_idx].length {
            // Insert after target piece
            self.pieces.insert(target_piece_idx + 1, new_piece);
        } else {
            // Split target piece into left and right
            let target = self.pieces[target_piece_idx].clone();
            let left_text = self.slice_piece(&target, 0, offset_in_piece);
            let right_text =
                self.slice_piece(&target, offset_in_piece, target.length - offset_in_piece);

            let left_lf = left_text.chars().filter(|&c| c == '\n').count();
            let right_lf = right_text.chars().filter(|&c| c == '\n').count();

            let left_piece = Piece {
                source: target.source,
                start: target.start,
                length: offset_in_piece,
                line_feeds: left_lf,
            };

            let right_piece = Piece {
                source: target.source,
                start: target.start + offset_in_piece,
                length: target.length - offset_in_piece,
                line_feeds: right_lf,
            };

            self.pieces[target_piece_idx] = left_piece;
            self.pieces.insert(target_piece_idx + 1, new_piece);
            self.pieces.insert(target_piece_idx + 2, right_piece);
        }

        self.update_cache(offset..offset, text);
    }

    pub fn delete(&mut self, offset: usize, length: usize) {
        if length == 0 || offset >= self.len() {
            return;
        }

        let end_offset = offset.saturating_add(length).min(self.len());
        let mut new_pieces = Vec::new();
        let mut curr_offset = 0;

        for p in &self.pieces {
            let piece_start = curr_offset;
            let piece_end = curr_offset + p.length;

            if piece_end <= offset || piece_start >= end_offset {
                // Entirely outside deletion range
                new_pieces.push(p.clone());
            } else {
                // Intersects deletion range
                if piece_start < offset {
                    // Retain left part
                    let left_len = offset - piece_start;
                    let left_text = self.slice_piece(p, 0, left_len);
                    let left_lf = left_text.chars().filter(|&c| c == '\n').count();
                    new_pieces.push(Piece {
                        source: p.source,
                        start: p.start,
                        length: left_len,
                        line_feeds: left_lf,
                    });
                }

                if piece_end > end_offset {
                    // Retain right part
                    let skip = end_offset - piece_start;
                    let right_len = piece_end - end_offset;
                    let right_text = self.slice_piece(p, skip, right_len);
                    let right_lf = right_text.chars().filter(|&c| c == '\n').count();
                    new_pieces.push(Piece {
                        source: p.source,
                        start: p.start + skip,
                        length: right_len,
                        line_feeds: right_lf,
                    });
                }
            }

            curr_offset += p.length;
        }

        self.pieces = new_pieces;
        self.update_cache(offset..end_offset, "");
    }

    fn slice_piece<'a>(&'a self, piece: &Piece, offset: usize, len: usize) -> &'a str {
        let base = match piece.source {
            BufferSource::Original => &self.original,
            BufferSource::Add => &self.add,
        };
        let s = piece.start + offset;
        &base[s..s + len]
    }

    pub fn position_to_offset(&mut self, row: usize, col: usize) -> usize {
        let line = self.line_slice(row);
        match self
            .line_offsets
            .as_ref()
            .and_then(|offsets| offsets.get(row))
        {
            Some(&(start, end)) => line
                .char_indices()
                .nth(col)
                .map_or(end, |(byte, _)| start + byte),
            None => self.len(),
        }
    }

    pub fn offset_to_position(&mut self, target_offset: usize) -> (usize, usize) {
        let Some(offsets) = &self.line_offsets else {
            return (0, 0);
        };
        let row = row_at_offset(offsets, target_offset);
        let line = self.line_slice(row);
        let relative = target_offset - offsets[row].0;
        (
            row,
            line[..line.floor_char_boundary(relative)].chars().count(),
        )
    }

    pub fn insert_at(&mut self, row: usize, col: usize, text: &str) {
        let offset = self.position_to_offset(row, col);
        self.insert(offset, text);
    }

    pub fn delete_range(
        &mut self,
        start_row: usize,
        start_col: usize,
        end_row: usize,
        end_col: usize,
    ) {
        let start_offset = self.position_to_offset(start_row, start_col);
        let end_offset = self.position_to_offset(end_row, end_col);
        if end_offset > start_offset {
            self.delete(start_offset, end_offset - start_offset);
        }
    }
}

fn row_at_offset(offsets: &[(usize, usize)], offset: usize) -> usize {
    offsets.partition_point(|&(start, _)| start <= offset) - 1
}

#[cfg(test)]
mod tests;
