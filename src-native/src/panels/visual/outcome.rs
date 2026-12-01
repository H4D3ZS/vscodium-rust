//! A rendered Mermaid diagram as the views consume it.

use super::job::Job;
use gpui_kit::gpui::RenderImage;
use std::sync::Arc;
use visual::mermaid::{rasterize, render_auto, Diag, Fix};

pub enum Outcome {
    Ready {
        svg: Arc<String>,
        /// The source that rendered (auto-repair may have changed it).
        code: Arc<String>,
        fix: Fix,
        image: Arc<RenderImage>,
        /// Intrinsic diagram size in px; the image may have more pixels.
        natural: (f32, f32),
    },
    Failed(Vec<Diag>),
}

/// App-dark canvas colour, painted behind transparent SVG regions.
const BACKDROP: [u8; 4] = [30, 32, 40, 255];

/// Raster scale: crisp on retina without a huge bitmap for small previews.
pub fn compute(code: &str, scale: f32) -> Outcome {
    let rendered = match render_auto(code, true) {
        Ok(r) => r,
        Err(d) => return Outcome::Failed(d),
    };
    match rasterize(&rendered.svg, scale, Some(BACKDROP)) {
        Ok(mut r) => {
            // gpui wants BGRA.
            for px in r.rgba.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            let Some(buf) = image::RgbaImage::from_raw(r.width, r.height, r.rgba) else {
                return failed("bitmap size mismatch");
            };
            let frame = image::Frame::new(buf);
            Outcome::Ready {
                svg: Arc::new(rendered.svg),
                code: Arc::new(rendered.code),
                fix: rendered.fix,
                image: Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(frame, 1))),
                natural: r.natural,
            }
        }
        Err(e) => failed(&e),
    }
}

fn failed(msg: &str) -> Outcome {
    Outcome::Failed(vec![Diag {
        line: None,
        col: None,
        message: msg.to_string(),
    }])
}

/// Render off the UI thread; `None` while the job cap is reached (retry later).
pub fn spawn(code: String, scale: f32) -> Option<Job<Outcome>> {
    Job::try_spawn(move || compute(&code, scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_image_and_reports_failures() {
        match compute("flowchart LR\nA-->B", 1.0) {
            Outcome::Ready { natural, image, .. } => {
                assert!(natural.0 > 10.0 && natural.1 > 10.0);
                assert_eq!(image.frame_count(), 1);
            }
            Outcome::Failed(d) => panic!("{d:?}"),
        }
        assert!(matches!(
            compute("flowchart LR\nsubgraph X\nA-->B", 1.0),
            Outcome::Failed(_)
        ));
    }
}
