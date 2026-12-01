//! Background work for the RE panel: a result slot the immutable render pass
//! polls, plus a one-shot timer that re-renders while something is loading.

use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Job<T>(Arc<Mutex<Option<Arc<T>>>>);

impl<T> Clone for Job<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Send + Sync + 'static> Job<T> {
    /// Run `f` on its own thread (analysis and decompilation can take minutes).
    pub fn spawn(f: impl FnOnce() -> T + Send + 'static) -> Self {
        let slot = Arc::new(Mutex::new(None));
        let out = slot.clone();
        std::thread::spawn(move || {
            if let (Ok(v), Ok(mut g)) = (
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)),
                out.lock(),
            ) {
                *g = Some(Arc::new(v));
            }
        });
        Self(slot)
    }

    pub fn get(&self) -> Option<Arc<T>> {
        self.0.lock().ok()?.clone()
    }
}

#[derive(Clone, Default)]
pub struct Poller(Arc<AtomicBool>);

impl Poller {
    pub fn schedule(&self, cx: &mut Context<HadesAppView>) {
        if self.0.swap(true, Ordering::SeqCst) {
            return;
        }
        let flag = self.0.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            flag.store(false, Ordering::SeqCst);
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::Job;
    use std::time::Duration;

    #[test]
    fn result_arrives_and_a_panic_leaves_the_slot_empty() {
        let ok = Job::spawn(|| 7);
        let bad: Job<i32> = Job::spawn(|| panic!("boom"));
        for _ in 0..200 {
            if ok.get().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(*ok.get().unwrap(), 7);
        std::thread::sleep(Duration::from_millis(50));
        assert!(bad.get().is_none());
    }
}
