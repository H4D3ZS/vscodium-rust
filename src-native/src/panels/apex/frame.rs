use super::*;

pub static ACTIVE_FRAME_SLOT: AtomicU8 = AtomicU8::new(0);
pub static SCREEN_FRAME_VERSION: AtomicU64 = AtomicU64::new(1);
pub static LIVE_RENDER_FRAME: std::sync::OnceLock<std::sync::RwLock<Option<Arc<RenderImage>>>> =
    std::sync::OnceLock::new();

pub fn get_live_screen_frame() -> Option<Arc<RenderImage>> {
    LIVE_RENDER_FRAME
        .get_or_init(|| std::sync::RwLock::new(None))
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

pub fn set_live_screen_frame(frame: Arc<RenderImage>) {
    if let Ok(mut guard) = LIVE_RENDER_FRAME
        .get_or_init(|| std::sync::RwLock::new(None))
        .write()
    {
        *guard = Some(frame);
    }
}
