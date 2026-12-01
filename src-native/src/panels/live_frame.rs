//! GPU lifetime for images that get replaced: mirror frames and image tabs.
//!
//! gpui uploads every `RenderImage` into the window's sprite atlas under a fresh
//! id and keeps that tile until `Window::drop_image`; dropping the `Arc` only
//! frees the CPU pixels. Paint sites wrap their frame in [`painted`], and each
//! view calls [`FrameRetainer::sweep`] at the end of `render`.

use gpui_kit::gpui::{RenderImage, Window};
use std::cell::RefCell;
use std::sync::Arc;

thread_local! {
    static PAINTING: RefCell<Vec<Arc<RenderImage>>> = const { RefCell::new(Vec::new()) };
}

/// Record that `frame` is about to be handed to `img()` in the current render.
pub fn painted(frame: Arc<RenderImage>) -> Arc<RenderImage> {
    PAINTING.with(|p| p.borrow_mut().push(frame.clone()));
    frame
}

/// The images a view painted in its previous render.
#[derive(Default)]
pub struct FrameRetainer {
    on_screen: Vec<Arc<RenderImage>>,
}

impl FrameRetainer {
    /// Call once the element tree is built: frees the atlas tile of every image
    /// the previous render painted and this one does not (replaced frame,
    /// stopped stream, closed tab, hidden panel).
    pub fn sweep(&mut self, window: &mut Window) {
        for old in self.advance() {
            let _ = window.drop_image(old);
        }
    }

    /// The window-free half of [`sweep`](Self::sweep); public for headless soak tests.
    #[doc(hidden)]
    pub fn advance(&mut self) -> Vec<Arc<RenderImage>> {
        let now = PAINTING.with(|p| std::mem::take(&mut *p.borrow_mut()));
        let mut gone = std::mem::replace(&mut self.on_screen, now);
        gone.retain(|old| !self.on_screen.iter().any(|new| new.id == old.id));
        gone
    }
}

/// Decode an encoded still (JPEG/PNG) into the BGRA layout `RenderImage` wants.
pub fn decode_frame(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let mut rgba = image::load_from_memory(bytes).ok()?.into_rgba8();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(
        image::Frame::new(rgba),
        1,
    ))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Arc<RenderImage> {
        let pixels = image::RgbaImage::new(1, 1);
        Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(image::Frame::new(pixels), 1)))
    }

    #[test]
    fn only_superseded_frames_are_released() {
        let mut retainer = FrameRetainer::default();
        let (still, first, second) = (frame(), frame(), frame());
        painted(still.clone());
        painted(first.clone());
        assert!(retainer.advance().is_empty());

        painted(still.clone());
        painted(second.clone());
        let gone = retainer.advance();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].id, first.id);

        // Nothing painted (stream stopped, tab closed): everything is released.
        assert_eq!(retainer.advance().len(), 2);
        assert!(retainer.advance().is_empty());
    }
}
