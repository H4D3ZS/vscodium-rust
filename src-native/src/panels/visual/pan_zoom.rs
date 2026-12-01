//! Shared pan/zoom model for the Mermaid canvas and the JSON graph canvas.
//! Pure maths; the views feed it the viewport and content sizes.

use gpui_kit::gpui::*;
use std::sync::{Arc, Mutex};

pub const MIN_ZOOM: f32 = 0.05;
pub const MAX_ZOOM: f32 = 8.0;

/// Latest on-screen rectangle of a canvas, written during prepaint.
#[derive(Clone, Default)]
pub struct ViewBounds(Arc<Mutex<[f32; 4]>>);

impl ViewBounds {
    pub fn set(&self, b: Bounds<Pixels>) {
        if let Ok(mut g) = self.0.lock() {
            *g = [
                b.origin.x.into(),
                b.origin.y.into(),
                b.size.width.into(),
                b.size.height.into(),
            ];
        }
    }
    pub fn size(&self) -> (f32, f32) {
        let g = self.0.lock().map(|g| *g).unwrap_or_default();
        if g[2] < 1.0 || g[3] < 1.0 {
            (800.0, 600.0)
        } else {
            (g[2], g[3])
        }
    }
    /// Window position -> position inside the canvas.
    pub fn local(&self, p: Point<Pixels>) -> (f32, f32) {
        let g = self.0.lock().map(|g| *g).unwrap_or_default();
        (f32::from(p.x) - g[0], f32::from(p.y) - g[1])
    }
}

/// An absolutely positioned probe that records the canvas bounds each frame.
pub fn bounds_probe(bounds: &ViewBounds) -> impl IntoElement {
    let slot = bounds.clone();
    canvas(move |b, _w, _cx| slot.set(b), |_, _, _, _| {})
        .absolute()
        .inset_0()
        .size_full()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanZoom {
    /// While true the transform is derived from the viewport (fit and centre).
    fit: bool,
    zoom: f32,
    pan: (f32, f32),
    drag_last: Option<(f32, f32)>,
}

impl Default for PanZoom {
    fn default() -> Self {
        Self {
            fit: true,
            zoom: 1.0,
            pan: (0.0, 0.0),
            drag_last: None,
        }
    }
}

impl PanZoom {
    /// `(zoom, pan)` for a viewport and content size, both in px.
    pub fn transform(&self, view: (f32, f32), content: (f32, f32)) -> (f32, (f32, f32)) {
        if !self.fit {
            return (self.zoom, self.pan);
        }
        let z = (view.0 / content.0.max(1.0))
            .min(view.1 / content.1.max(1.0))
            .mul_add(0.94, 0.0)
            .clamp(MIN_ZOOM, 2.0);
        (
            z,
            (
                (view.0 - content.0 * z) / 2.0,
                (view.1 - content.1 * z) / 2.0,
            ),
        )
    }

    pub fn fit(&mut self) {
        *self = Self {
            drag_last: self.drag_last,
            ..Self::default()
        };
    }

    pub fn is_fit(&self) -> bool {
        self.fit
    }

    /// Zoom by `factor`, keeping the content under `anchor` (canvas coords) fixed.
    pub fn zoom_at(
        &mut self,
        factor: f32,
        anchor: (f32, f32),
        view: (f32, f32),
        content: (f32, f32),
    ) {
        let (z, p) = self.transform(view, content);
        let nz = (z * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let k = nz / z;
        self.pan = (
            anchor.0 - (anchor.0 - p.0) * k,
            anchor.1 - (anchor.1 - p.1) * k,
        );
        self.zoom = nz;
        self.fit = false;
    }

    pub fn zoom_center(&mut self, factor: f32, view: (f32, f32), content: (f32, f32)) {
        self.zoom_at(factor, (view.0 / 2.0, view.1 / 2.0), view, content);
    }

    pub fn actual_size(&mut self, view: (f32, f32), content: (f32, f32)) {
        let z = self.transform(view, content).0;
        self.zoom_center(1.0 / z, view, content);
    }

    pub fn percent(&self, view: (f32, f32), content: (f32, f32)) -> u32 {
        (self.transform(view, content).0 * 100.0).round() as u32
    }

    pub fn drag_start(&mut self, at: (f32, f32)) {
        self.drag_last = Some(at);
    }

    pub fn drag_end(&mut self) {
        self.drag_last = None;
    }

    /// Returns true when the view moved.
    pub fn drag_to(&mut self, at: (f32, f32), view: (f32, f32), content: (f32, f32)) -> bool {
        let Some(last) = self.drag_last else {
            return false;
        };
        let (z, p) = self.transform(view, content);
        self.zoom = z;
        self.pan = (p.0 + at.0 - last.0, p.1 + at.1 - last.1);
        self.fit = false;
        self.drag_last = Some(at);
        true
    }
}

/// Wheel delta in px -> zoom factor.
pub fn wheel_factor(delta: ScrollDelta) -> f32 {
    let dy = match delta {
        ScrollDelta::Lines(d) => d.y * 40.0,
        ScrollDelta::Pixels(d) => f32::from(d.y),
    };
    (dy * 0.0025).exp()
}

#[cfg(test)]
mod tests {
    use super::{PanZoom, MAX_ZOOM};

    const VIEW: (f32, f32) = (800.0, 600.0);
    const CONTENT: (f32, f32) = (400.0, 300.0);

    #[test]
    fn fit_centres_content() {
        let pz = PanZoom::default();
        let (z, p) = pz.transform(VIEW, CONTENT);
        assert!((z - 1.88).abs() < 0.01);
        assert!((p.0 - (800.0 - 400.0 * z) / 2.0).abs() < 0.01);
    }

    #[test]
    fn zoom_keeps_anchor_fixed_and_clamps() {
        let mut pz = PanZoom::default();
        let anchor = (300.0, 200.0);
        let (z0, p0) = pz.transform(VIEW, CONTENT);
        let content_pt = ((anchor.0 - p0.0) / z0, (anchor.1 - p0.1) / z0);
        pz.zoom_at(1.5, anchor, VIEW, CONTENT);
        let (z1, p1) = pz.transform(VIEW, CONTENT);
        assert!((z1 - z0 * 1.5).abs() < 1e-4);
        assert!((content_pt.0 * z1 + p1.0 - anchor.0).abs() < 1e-3);
        for _ in 0..50 {
            pz.zoom_center(2.0, VIEW, CONTENT);
        }
        assert_eq!(pz.transform(VIEW, CONTENT).0, MAX_ZOOM);
        pz.fit();
        assert!(pz.is_fit());
    }

    #[test]
    fn drag_pans_only_while_held() {
        let mut pz = PanZoom::default();
        assert!(!pz.drag_to((10.0, 10.0), VIEW, CONTENT));
        pz.drag_start((100.0, 100.0));
        let before = pz.transform(VIEW, CONTENT).1;
        assert!(pz.drag_to((130.0, 90.0), VIEW, CONTENT));
        let after = pz.transform(VIEW, CONTENT).1;
        assert_eq!((after.0 - before.0, after.1 - before.1), (30.0, -10.0));
        pz.drag_end();
        assert!(!pz.drag_to((0.0, 0.0), VIEW, CONTENT));
    }
}
