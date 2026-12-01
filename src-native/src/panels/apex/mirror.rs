use super::*;

/// go-ios children and reader threads belonging to the current mirror cycle.
pub(super) static MIRROR_SESSION: ProcessSession = ProcessSession::new();

pub fn start_screen_mirror_background(udid: String) {
    // Ends any earlier cycle first, so a restart never doubles processes or readers.
    let generation = MIRROR_SESSION.restart();
    // 1. Ensure WDA port forwarding (8100) is ready in the background for instant native touch/buttons.
    // Called on this thread so a following stop is ordered after it.
    start_wda_forward_background(udid.clone());
    std::thread::spawn(move || {
        if let Ok(mut a) = get_apex_state().lock() {
            // Checked under the state lock so a concurrent stop cannot be undone.
            if !MIRROR_SESSION.is_current(generation) {
                return;
            }
            a.mirror_active = true;
            a.mirror_stream_url = "http://127.0.0.1:3333".to_string();
            a.jb_console.push(format!("[ip-panel] starting real-time physical device mirror ({udid})..."));
        }

        // 2. Start screen video pipeline
        if let Some(go_ios) = ::engine::domain::sentinel::jbops::go_ios_path() {
            launch_mirror_processes(&go_ios, &udid, generation);
        }
        if !MIRROR_SESSION.is_current(generation) {
            return;
        }
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push("[ip-panel] ✓ Real-time native stream active on http://127.0.0.1:3333/ (zero-delay pump)".to_string());
        }

        // Spawn live real-time frame pump to continuously update screen
        start_mjpeg_stream_reader(udid.clone(), generation);
        // Also take initial frame immediately
        capture_device_screenshot_background(udid);
    });
}

pub(super) fn spawn_mirror_child(go_ios: &Path, args: &[&str], generation: u64) {
    let mut cmd = std::process::Command::new(go_ios);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    if let Ok(child) = cmd.spawn() {
        MIRROR_SESSION.adopt(generation, child);
    }
}

pub(super) fn launch_mirror_processes(go_ios: &Path, udid: &str, generation: u64) {
    // First ensure userspace tunnel is active for iOS 18
    spawn_mirror_child(go_ios, &["tunnel", "start", "--userspace", "--udid", udid], generation);
    std::thread::sleep(std::time::Duration::from_millis(300));
    // A stale cycle must not free port 3333: a newer cycle's stream may own it.
    if !MIRROR_SESSION.is_current(generation) {
        return;
    }
    free_mirror_stream_port();

    // Start screenshot stream
    let stream_args = ["screenshot", "--stream", "--port=3333", "--udid", udid, "--tunnel-info-port=60105"];
    spawn_mirror_child(go_ios, &stream_args, generation);
    std::thread::sleep(std::time::Duration::from_millis(350));
}

/// Clear any previous process holding port 3333 (cross-platform Windows & GNU/Linux)
pub(super) fn free_mirror_stream_port() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut k = std::process::Command::new("cmd");
        k.args(["/C", "for /f \"tokens=5\" %a in ('netstat -aon ^| findstr :3333 ^| findstr LISTENING') do taskkill /F /PID %a"]);
        k.creation_flags(0x08000000);
        let _ = k.output();
    }
    #[cfg(not(windows))]
    {
        let mut k = std::process::Command::new("sh");
        k.args(["-c", "fuser -k 3333/tcp 2>/dev/null || true"]);
        let _ = k.output();
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
}

pub(super) fn start_mjpeg_stream_reader(udid: String, generation: u64) {
    std::thread::spawn(move || {
        run_screen_reader(&udid, &|| !MIRROR_SESSION.is_current(generation));
    });
}

pub(super) fn publish_screen_frame(frame: Arc<RenderImage>) {
    set_live_screen_frame(frame);
    let cur_ver = SCREEN_FRAME_VERSION.fetch_add(1, Ordering::SeqCst);
    let next_slot = (cur_ver % 4) as u8;
    ACTIVE_FRAME_SLOT.store(next_slot, Ordering::Release);
}

/// Pump the MJPEG server on :3333 until `cancelled`, falling back to single
/// screenshots (with backoff while they keep failing). Blocks the caller.
pub fn run_screen_reader(udid: &str, cancelled: &dyn Fn() -> bool) {
    use std::time::Duration;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_millis(2000))
        .build();
    let Ok(client) = client else { return };
    let mut backoff = Backoff::new(Duration::from_millis(150), Duration::from_secs(5));

    while !cancelled() {
        let streamed = client
            .get("http://127.0.0.1:3333/")
            .send()
            .is_ok_and(|resp| pump_mjpeg(resp, cancelled));
        // If stream server is idle or restarting, take a direct screenshot fallback
        let delay = if streamed {
            backoff.reset();
            Duration::from_millis(10)
        } else if capture_device_screenshot_blocking(udid, cancelled) {
            backoff.reset();
            Duration::from_millis(150)
        } else {
            backoff.next_delay()
        };
        sleep_unless(delay, cancelled);
    }
}

/// Byte range of the newest complete JPEG in `buf`.
pub(super) fn last_complete_jpeg(buf: &[u8]) -> Option<(usize, usize)> {
    let mut newest = None;
    let mut search_idx = 0;
    while let Some(start) = buf[search_idx..].windows(2).position(|w| w == b"\xff\xd8") {
        let abs_start = search_idx + start;
        let Some(end_offset) = buf[abs_start + 2..].windows(2).position(|w| w == b"\xff\xd9") else {
            break;
        };
        search_idx = abs_start + 2 + end_offset + 2;
        newest = Some((abs_start, search_idx));
    }
    newest
}

/// Publish only the newest frame of each read (stale ones add latency).
/// Returns whether any frame was decoded.
pub(super) fn pump_mjpeg(mut resp: impl std::io::Read, cancelled: &dyn Fn() -> bool) -> bool {
    let mut buf = Vec::with_capacity(1_048_576);
    let mut chunk = [0u8; 65536];
    let mut got_frame = false;
    while !cancelled() {
        let Ok(n @ 1..) = resp.read(&mut chunk) else { break };
        buf.extend_from_slice(&chunk[..n]);
        if let Some((start, end)) = last_complete_jpeg(&buf) {
            if let Some(frame) = decode_frame(&buf[start..end]) {
                publish_screen_frame(frame);
                got_frame = true;
            }
            buf.drain(..end);
        }
        if buf.len() > 2_000_000 {
            buf.clear();
        }
    }
    got_frame
}

pub fn stop_screen_mirror_background() {
    MIRROR_SESSION.restart();
    WDA_FORWARD.restart();
    if let Ok(mut a) = get_apex_state().lock() {
        a.mirror_active = false;
        a.wda_forwarded = false;
        a.jb_console.push("[ip-panel] stream paused".to_string());
    }
}

/// Starts the real CoreDevice protocol mirror (usbmux -> RSD tunnel ->
/// DisplayService -> HEVC/RTP, pure Rust via the `idevice` crate) for iOS 17+.
/// Unlike [`start_screen_mirror_background`]'s go-ios MJPEG screenshot stream,
/// this is true video with modern HID tap/swipe input — but it renders in its
/// own `mpv` window rather than this panel's inline texture, since there's no
/// in-process HEVC decoder here yet (`mirror_core::start` already spawns its
/// own dedicated OS thread, so this call returns immediately).
pub fn start_coredevice_mirror_background(udid: String) {
    use ::engine::domain::mobile::coredevice::mirror_core;

    let log: mirror_core::LogSink = std::sync::Arc::new(|stream, line| {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!("[coredevice:{stream}] {line}"));
        }
    });
    if let Err(e) = mirror_core::start(udid, log) {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!("[coredevice:err] {e}"));
        }
    }
}

pub fn stop_coredevice_mirror_background() {
    if let Err(e) = ::engine::domain::mobile::coredevice::mirror_core::stop() {
        if let Ok(mut a) = get_apex_state().lock() {
            a.jb_console.push(format!("[coredevice:err] {e}"));
        }
    }
}

