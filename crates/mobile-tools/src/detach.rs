//! Bare `tokio::spawn` panics without an ambient runtime; this falls back to
//! a dedicated std::thread with a current-thread runtime.
use std::future::Future;

pub fn spawn_detached<F>(fut: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => { handle.spawn(fut); }
        Err(_) => {
            std::thread::Builder::new()
                .name("detached-task".into())
                .spawn(move || {
                    if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        rt.block_on(fut);
                    }
                })
                .ok();
        }
    }
}
