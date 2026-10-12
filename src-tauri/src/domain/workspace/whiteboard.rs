//! Whiteboard model — freehand strokes, undo, and persistence.
//!
//! Ported from upstream's `WhiteboardPane`. The model lives here, away from
//! any UI type, so it is tested without a window: a stroke is a colour, a width
//! and the points the pointer passed through, in board coordinates.
//!
//! Board coordinates are normalised 0..1 on both axes rather than pixels, so a
//! board drawn in a narrow side pane still reads correctly when the pane is
//! resized or reopened at another size — pixel coordinates would smear.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Stroke {
    /// `0xRRGGBB`.
    pub color: u32,
    /// Width as a fraction of the board's smaller side, so it scales too.
    pub width: f32,
    pub points: Vec<Point>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct Board {
    pub strokes: Vec<Stroke>,
}

/// Points closer than this (in board units) are dropped: a pointer at 60Hz
/// emits far more samples than a drawing needs, and keeping them all makes the
/// board heavy to render and to store for no visible gain.
const MIN_STEP: f32 = 0.002;

impl Board {
    /// Begin a stroke at `p`.
    pub fn begin(&mut self, color: u32, width: f32, p: Point) {
        self.strokes.push(Stroke {
            color,
            width: width.clamp(0.001, 0.2),
            points: vec![clamp_point(p)],
        });
    }

    /// Extend the stroke in progress. Ignored when nothing is in progress, and
    /// when the pointer has barely moved.
    pub fn extend(&mut self, p: Point) {
        let p = clamp_point(p);
        let Some(stroke) = self.strokes.last_mut() else {
            return;
        };
        if let Some(last) = stroke.points.last() {
            if (last.x - p.x).abs() < MIN_STEP && (last.y - p.y).abs() < MIN_STEP {
                return;
            }
        }
        stroke.points.push(p);
    }

    /// Finish the stroke in progress, discarding it if it never went anywhere
    /// (a click that was not a drag leaves no mark).
    pub fn end(&mut self) {
        if self.strokes.last().map(|s| s.points.len() < 2).unwrap_or(false) {
            self.strokes.pop();
        }
    }

    pub fn undo(&mut self) -> bool {
        self.strokes.pop().is_some()
    }

    pub fn clear(&mut self) {
        self.strokes.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty()
    }

    /// Segments to draw: `(from, to, color, width)` in board coordinates.
    ///
    /// A renderer with no path primitive can draw each segment on its own; one
    /// with paths can group by stroke.
    pub fn segments(&self) -> Vec<(Point, Point, u32, f32)> {
        let mut out = Vec::new();
        for stroke in &self.strokes {
            for pair in stroke.points.windows(2) {
                out.push((pair[0], pair[1], stroke.color, stroke.width));
            }
        }
        out
    }

    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    /// Load a board, or an empty one. A corrupt file is not worth an error
    /// dialog — it is a drawing.
    pub fn load(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }
}

fn clamp_point(p: Point) -> Point {
    Point { x: p.x.clamp(0.0, 1.0), y: p.y.clamp(0.0, 1.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    #[test]
    fn a_drag_becomes_one_stroke_and_a_click_leaves_nothing() {
        let mut b = Board::default();
        b.begin(0xff0000, 0.01, p(0.1, 0.1));
        b.extend(p(0.5, 0.5));
        b.extend(p(0.9, 0.2));
        b.end();
        assert_eq!(b.strokes.len(), 1);
        assert_eq!(b.strokes[0].points.len(), 3);

        // Press and release without moving: no mark.
        b.begin(0xff0000, 0.01, p(0.2, 0.2));
        b.end();
        assert_eq!(b.strokes.len(), 1);
    }

    #[test]
    fn jitter_is_dropped_and_coordinates_stay_on_the_board() {
        let mut b = Board::default();
        b.begin(0x00ff00, 0.01, p(0.5, 0.5));
        // Sub-threshold movement adds nothing.
        b.extend(p(0.5005, 0.5005));
        assert_eq!(b.strokes[0].points.len(), 1);
        // Real movement does.
        b.extend(p(0.6, 0.6));
        assert_eq!(b.strokes[0].points.len(), 2);

        // Dragging outside the pane clamps instead of recording off-board points.
        b.extend(p(5.0, -3.0));
        let last = *b.strokes[0].points.last().unwrap();
        assert_eq!(last, p(1.0, 0.0));

        // An absurd width cannot swallow the board.
        b.begin(0, 99.0, p(0.1, 0.1));
        assert!(b.strokes[1].width <= 0.2);
    }

    #[test]
    fn extend_without_a_stroke_is_a_no_op() {
        let mut b = Board::default();
        b.extend(p(0.5, 0.5));
        assert!(b.is_empty());
        assert!(!b.undo());
    }

    #[test]
    fn undo_and_clear_remove_strokes() {
        let mut b = Board::default();
        for i in 0..3 {
            b.begin(0, 0.01, p(0.1 * i as f32, 0.1));
            b.extend(p(0.9, 0.9));
            b.end();
        }
        assert_eq!(b.strokes.len(), 3);
        assert!(b.undo());
        assert_eq!(b.strokes.len(), 2);
        b.clear();
        assert!(b.is_empty());
    }

    #[test]
    fn segments_cover_every_pair_of_points() {
        let mut b = Board::default();
        b.begin(0x123456, 0.02, p(0.0, 0.0));
        b.extend(p(0.5, 0.0));
        b.extend(p(1.0, 0.0));
        b.end();
        let segs = b.segments();
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].0, p(0.0, 0.0));
        assert_eq!(segs[0].1, p(0.5, 0.0));
        assert_eq!(segs[1].2, 0x123456);
        assert_eq!(segs[1].3, 0.02);
    }

    #[test]
    fn round_trips_through_a_file_and_survives_a_corrupt_one() {
        let dir = std::env::temp_dir().join(format!("wb-{}", std::process::id()));
        let path = dir.join("board.json");
        let mut b = Board::default();
        b.begin(0xabcdef, 0.03, p(0.2, 0.3));
        b.extend(p(0.8, 0.7));
        b.end();
        b.save(&path).unwrap();
        assert_eq!(Board::load(&path), b);

        std::fs::write(&path, "not json").unwrap();
        assert!(Board::load(&path).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
