//! Background work for the visual panels. Results land in a shared slot that
//! the (immutable) render pass reads; a one-shot timer re-renders until then.

use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// At most this many visual jobs run at once (rasterising is CPU heavy).
const MAX_INFLIGHT: usize = 3;

fn global_gate() -> &'static Arc<AtomicUsize> {
    static GATE: OnceLock<Arc<AtomicUsize>> = OnceLock::new();
    GATE.get_or_init(Arc::default)
}

pub struct Job<T>(Arc<Mutex<Option<Arc<T>>>>);

impl<T> Clone for Job<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Send + Sync + 'static> Job<T> {
    /// Start `f` on a thread; `None` when the in-flight cap is reached.
    pub fn try_spawn(f: impl FnOnce() -> T + Send + 'static) -> Option<Self> {
        Self::try_spawn_in(global_gate(), MAX_INFLIGHT, f)
    }

    fn try_spawn_in(
        gate: &Arc<AtomicUsize>,
        max: usize,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> Option<Self> {
        if gate.fetch_add(1, Ordering::SeqCst) >= max {
            gate.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        let slot = Arc::new(Mutex::new(None));
        let (out, gate) = (slot.clone(), gate.clone());
        std::thread::spawn(move || {
            let value = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            gate.fetch_sub(1, Ordering::SeqCst);
            if let (Ok(v), Ok(mut g)) = (value, out.lock()) {
                *g = Some(Arc::new(v));
            }
        });
        Some(Self(slot))
    }

    pub fn get(&self) -> Option<Arc<T>> {
        self.0.lock().ok()?.clone()
    }
}

/// Re-render shortly, once, while something is still loading.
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
                .timer(Duration::from_millis(120))
                .await;
            flag.store(false, Ordering::SeqCst);
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Job, MAX_INFLIGHT};
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[test]
    fn result_arrives_and_cap_is_enforced() {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let rx = Arc::new(Mutex::new(rx));
        let gate = Arc::new(AtomicUsize::new(0));
        let mut held = Vec::new();
        for _ in 0..MAX_INFLIGHT {
            let rx = rx.clone();
            held.push(
                Job::try_spawn_in(&gate, MAX_INFLIGHT, move || {
                    let _ = rx.lock().unwrap().recv();
                    1
                })
                .expect("under cap"),
            );
        }
        assert!(Job::try_spawn_in(&gate, MAX_INFLIGHT, || 0).is_none());
        for _ in 0..MAX_INFLIGHT {
            tx.send(()).unwrap();
        }
        for j in &held {
            for _ in 0..200 {
                if j.get().is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(*j.get().unwrap(), 1);
        }
    }
}
