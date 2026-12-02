//! Responsive layout, Flutter/Material-style (the model waft borrows): the
//! window width maps to a [`SizeClass`], and side panels are sized against the
//! available space at that breakpoint instead of fixed pixels. The "MediaQuery
//! + constraints" idea ported to gpui — no new dependency.

/// Width breakpoints (logical px), tuned for a two-sidebar desktop IDE.
pub const COMPACT: f32 = 820.0;
pub const MEDIUM: f32 = 1180.0;

/// The activity bar (fixed icon rail) on the far left.
pub const ACTIVITY: f32 = 48.0;

/// Window size class, like Material's compact / medium / expanded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeClass {
    /// Very narrow: the editor gets priority; side panels shrink hard.
    Compact,
    /// One comfortable side panel beside the editor.
    Medium,
    /// Both side panels beside the editor.
    Expanded,
}

impl SizeClass {
    pub fn from_width(window_w: f32) -> Self {
        if window_w < COMPACT {
            SizeClass::Compact
        } else if window_w < MEDIUM {
            SizeClass::Medium
        } else {
            SizeClass::Expanded
        }
    }

    /// Minimum editor width guaranteed at this size class: wider windows let the
    /// editor keep more; narrow windows guarantee only a usable minimum.
    pub fn min_editor(self) -> f32 {
        match self {
            SizeClass::Compact => 320.0,
            SizeClass::Medium => 420.0,
            SizeClass::Expanded => 520.0,
        }
    }
}

/// Reserve more editor space as the window grows. Interpolate around the
/// breakpoints so growing the window never makes its docks narrower.
pub fn editor_reserve(window_w: f32) -> f32 {
    let transition = |start: f32, end: f32| ((window_w - start) / (end - start)).clamp(0.0, 1.0);
    let compact = SizeClass::Compact.min_editor();
    let medium = SizeClass::Medium.min_editor();
    let expanded = SizeClass::Expanded.min_editor();
    compact + (medium - compact) * transition(COMPACT - 30.0, COMPACT + 110.0)
        + (expanded - medium) * transition(MEDIUM - 140.0, MEDIUM)
}

/// Rendered left/right sidebar widths for `window_w`, honoring which panels are
/// open and keeping the editor at least [`SizeClass::min_editor`] wide. When the
/// two open sidebars would crowd the editor, they shrink proportionally; a
/// sidebar can reach 0 (hidden this frame) on a very narrow window.
pub fn docked_widths(
    window_w: f32,
    left_open: bool,
    left_w: f32,
    right_open: bool,
    right_w: f32,
    reserved: f32,
) -> (f32, f32) {
    let avail = (window_w - ACTIVITY - reserved - editor_reserve(window_w)).max(0.0);
    let left = if left_open { left_w } else { 0.0 };
    let right = if right_open { right_w } else { 0.0 };
    let want = left + right;
    if want <= avail || want <= 0.0 {
        return (left, right);
    }
    let scale = avail / want;
    (left * scale, right * scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breakpoints_map_to_size_classes() {
        assert_eq!(SizeClass::from_width(600.0), SizeClass::Compact);
        assert_eq!(SizeClass::from_width(1000.0), SizeClass::Medium);
        assert_eq!(SizeClass::from_width(1600.0), SizeClass::Expanded);
        assert!(SizeClass::Compact.min_editor() < SizeClass::Expanded.min_editor());
    }

    #[test]
    fn widening_never_shrinks_the_docks_at_breakpoints() {
        let mut previous_right = 0.0;
        for width in 800..=1600 {
            let (left, right) = docked_widths(width as f32, true, 500.0, true, 500.0, 5.0);
            assert!(right >= previous_right);
            assert!(left + right + ACTIVITY + 5.0 + editor_reserve(width as f32) <= width as f32 + 0.1);
            previous_right = right;
        }
    }

    #[test]
    fn wide_window_keeps_stored_widths() {
        assert_eq!(
            docked_widths(1600.0, true, 248.0, true, 320.0, 0.0),
            (248.0, 320.0)
        );
    }

    #[test]
    fn crowded_window_shrinks_both_proportionally() {
        // 1200px expanded: avail = 1200 - 48 - 0 - 520 = 632; want = 500+500 -> scale 0.632
        let (l, r) = docked_widths(1200.0, true, 500.0, true, 500.0, 0.0);
        assert!(
            (l - 316.0).abs() < 1.0 && (r - 316.0).abs() < 1.0,
            "{l},{r}"
        );
    }

    #[test]
    fn a_closed_panel_contributes_no_width() {
        assert_eq!(
            docked_widths(1000.0, false, 248.0, true, 320.0, 0.0),
            (0.0, 320.0)
        );
    }

    #[test]
    fn reserved_space_eg_iphone_mirror_is_subtracted() {
        // The mirror takes 400px, so the sidebars get less before they shrink.
        let (l, r) = docked_widths(1400.0, true, 300.0, true, 300.0, 400.0);
        assert!(l + r <= 1400.0 - ACTIVITY - 400.0 - SizeClass::Expanded.min_editor() + 1.0);
    }
}
