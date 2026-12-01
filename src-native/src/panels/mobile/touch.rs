//! Pointer state for the mirrored iPhone screen: where the screen was laid out, where a press
//! began, and the tap ripple. Press/release pairs are classified into gestures by pure code.

use std::sync::RwLock;
use std::time::Instant;

/// Logical iPhone screen in points; gestures are reported normalized to 0..1 of it.
pub(super) const PT_W: f64 = 414.0;
pub(super) const PT_H: f64 = 896.0;

/// (origin x, origin y, width, height) of the painted screen in window coordinates.
type Bounds = (f32, f32, f32, f32);

static BOUNDS: RwLock<Option<Bounds>> = RwLock::new(None);
static PRESS: RwLock<Option<(f64, f64, Instant)>> = RwLock::new(None);
static RIPPLE: RwLock<Option<(f32, f32, Instant)>> = RwLock::new(None);

#[derive(Debug, PartialEq)]
pub(super) enum Gesture {
    Tap {
        nx: f64,
        ny: f64,
    },
    Swipe {
        from: (f64, f64),
        to: (f64, f64),
        duration: f64,
    },
}

pub(super) fn set_bounds(b: Bounds) {
    if let Ok(mut g) = BOUNDS.write() {
        *g = Some(b);
    }
}

fn bounds() -> Bounds {
    BOUNDS
        .read()
        .ok()
        .and_then(|g| *g)
        .unwrap_or((0.0, 0.0, 390.0, 844.0))
}

/// Window position clamped into the screen, relative to its origin.
fn local(x: f32, y: f32) -> (f32, f32) {
    let (ox, oy, w, h) = bounds();
    ((x - ox).clamp(0.0, w), (y - oy).clamp(0.0, h))
}

fn set_ripple(x: f32, y: f32) {
    if let Ok(mut r) = RIPPLE.write() {
        *r = Some((x, y, Instant::now()));
    }
}

pub(super) fn press(x: f32, y: f32) {
    let (lx, ly) = local(x, y);
    if let Ok(mut p) = PRESS.write() {
        *p = Some((lx as f64, ly as f64, Instant::now()));
    }
    set_ripple(lx, ly);
}

/// Moves the ripple while a press is held; false when nothing is pressed.
pub(super) fn drag(x: f32, y: f32) -> bool {
    let pressed = PRESS.read().map(|p| p.is_some()).unwrap_or(false);
    if pressed {
        let (lx, ly) = local(x, y);
        set_ripple(lx, ly);
    }
    pressed
}

/// Ends the current press; `None` when there was none.
pub(super) fn release(x: f32, y: f32) -> Option<Gesture> {
    let (lx, ly) = local(x, y);
    set_ripple(lx, ly);
    let (sx, sy, started) = PRESS.write().ok().and_then(|mut p| p.take())?;
    let (_, _, w, h) = bounds();
    Some(classify(
        (sx, sy),
        (lx as f64, ly as f64),
        (w as f64, h as f64),
        started.elapsed().as_secs_f64(),
    ))
}

/// Last ripple position while it is still animating (350 ms).
pub(super) fn live_ripple() -> Option<(f32, f32, u128)> {
    let (x, y, at) = RIPPLE.read().ok().and_then(|g| *g)?;
    let ms = at.elapsed().as_millis();
    (ms < 350).then_some((x, y, ms))
}

/// Tap or swipe from a press at `start` and release at `end` (both local to a `size` canvas that
/// letterboxes the phone). Short or quick movements count as taps.
pub(super) fn classify(
    start: (f64, f64),
    end: (f64, f64),
    size: (f64, f64),
    elapsed: f64,
) -> Gesture {
    let (w, h) = size;
    let aspect = PT_W / PT_H;
    let (disp_w, disp_h, off_x, off_y) = if w > 0.0 && h > 0.0 {
        if w / h > aspect {
            let dw = h * aspect;
            (dw, h, (w - dw) / 2.0, 0.0)
        } else {
            let dh = w / aspect;
            (w, dh, 0.0, (h - dh) / 2.0)
        }
    } else {
        (390.0, 844.0, 0.0, 0.0)
    };
    let norm = |v: f64, off: f64, disp: f64| {
        if disp > 0.0 {
            ((v - off) / disp).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let from = (norm(start.0, off_x, disp_w), norm(start.1, off_y, disp_h));
    let to = (norm(end.0, off_x, disp_w), norm(end.1, off_y, disp_h));
    let dist = ((end.0 - start.0).powi(2) + (end.1 - start.1).powi(2)).sqrt();
    if dist < 15.0 || (elapsed < 0.28 && dist < 32.0) {
        Gesture::Tap { nx: to.0, ny: to.1 }
    } else {
        Gesture::Swipe {
            from,
            to,
            duration: elapsed.clamp(0.12, 0.55),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_press_is_a_tap_at_the_release_point() {
        // Canvas matches the phone aspect exactly, so there is no letterbox.
        let g = classify((207.0, 448.0), (210.0, 450.0), (414.0, 896.0), 0.1);
        assert!(
            matches!(g, Gesture::Tap { nx, ny } if (nx - 0.507).abs() < 0.01 && (ny - 0.502).abs() < 0.01)
        );
    }

    #[test]
    fn long_drag_is_a_swipe_with_clamped_duration() {
        match classify((200.0, 700.0), (200.0, 100.0), (414.0, 896.0), 5.0) {
            Gesture::Swipe { from, to, duration } => {
                assert!(from.1 > to.1);
                assert_eq!(duration, 0.55);
            }
            other => panic!("expected swipe, got {other:?}"),
        }
    }

    #[test]
    fn letterboxed_canvas_maps_inside_the_phone() {
        // Wide canvas: phone is centered horizontally, so the canvas center maps to 0.5.
        let g = classify((400.0, 400.0), (400.0, 400.0), (800.0, 800.0), 0.05);
        assert!(matches!(g, Gesture::Tap { nx, .. } if (nx - 0.5).abs() < 1e-9));
    }
}
