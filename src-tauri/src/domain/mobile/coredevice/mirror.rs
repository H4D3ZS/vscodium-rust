//! Tauri command surface over [`super::mirror_core`] — the actual CoreDevice
//! mirror transport/session logic lives there (no `tauri` dependency, so it
//! also builds into the gpui shell). This file is just the adapter: translate
//! `mirror_core`'s shell-agnostic [`LogSink`](super::mirror_core::LogSink)
//! callback into a `coredevice:mirror-log` Tauri event, and expose
//! `#[tauri::command]`s the WebView frontend can `invoke()`.

use std::sync::Arc;

use tauri::{AppHandle, Emitter};

use super::mirror_core::{self, LogSink, MirrorStartResult};

/// See [`mirror_core::start`] for why this must stay fire-and-forget rather
/// than `.await`ing setup inline — the reasoning (an rustc HRTB limitation on
/// `idevice`'s async-fn-in-trait methods) is unchanged by this file's split;
/// `mirror_core::start` already runs the session on its own dedicated thread,
/// so this wrapper never touches an `idevice` call directly.
#[tauri::command]
pub async fn coredevice_mirror_start(app: AppHandle, udid: String) -> Result<MirrorStartResult, String> {
    let sink: LogSink = Arc::new(move |stream, line| {
        let _ = app.emit("coredevice:mirror-log", serde_json::json!({ "stream": stream, "line": line }));
    });
    mirror_core::start(udid, sink)
}

#[tauri::command]
pub fn coredevice_hid_tap(x: u16, y: u16) -> Result<(), String> {
    mirror_core::hid_tap(x, y)
}

#[tauri::command]
pub fn coredevice_hid_swipe(x1: u16, y1: u16, x2: u16, y2: u16, steps: Option<u32>, delay_ms: Option<u64>) -> Result<(), String> {
    mirror_core::hid_swipe(x1, y1, x2, y2, steps, delay_ms)
}

#[tauri::command]
pub fn coredevice_mirror_stop() -> Result<(), String> {
    mirror_core::stop()
}
