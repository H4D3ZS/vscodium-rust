use super::*;

pub(super) static CAPTURE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
/// go-ios blocks indefinitely when the tunnel or device is wedged.
pub(super) const GO_IOS_CAPTURE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// One-shot refresh after a UI action. Skipped while another capture is running.
pub fn capture_device_screenshot_background(udid: String) {
    if udid.trim().is_empty() {
        return;
    }
    let Some(flight) = SingleFlight::acquire(&CAPTURE_IN_FLIGHT) else { return };
    std::thread::spawn(move || {
        let _flight = flight;
        capture_device_screenshot(&udid, &|| false);
    });
}

/// Capture on the calling thread. False if nothing was captured, including when
/// another capture is already running.
pub(super) fn capture_device_screenshot_blocking(udid: &str, cancelled: &dyn Fn() -> bool) -> bool {
    if udid.trim().is_empty() {
        return false;
    }
    let Some(_flight) = SingleFlight::acquire(&CAPTURE_IN_FLIGHT) else { return false };
    capture_device_screenshot(udid, cancelled)
}

pub(super) fn capture_device_screenshot(udid: &str, cancelled: &dyn Fn() -> bool) -> bool {
    if let Ok(mut a) = get_apex_state().lock() {
        a.jb_console.push(format!("[screenshot] capturing frame from iOS device ({udid})..."));
    }
    let frame = frame_from_stream_server().or_else(|| frame_from_go_ios(udid, cancelled));
    if cancelled() {
        return false;
    }
    let captured = frame.is_some();
    if let Some(frame) = frame {
        publish_screen_frame(frame);
    }
    if let Ok(mut a) = get_apex_state().lock() {
        a.jb_console.push(if captured {
            "[screenshot] frame captured into GPU memory".to_string()
        } else {
            "[screenshot] capture failed: no frame from go-ios or the tunnel — check the device session"
                .to_string()
        });
    }
    captured
}

/// First complete JPEG from the :3333 server, if it answers quickly.
pub(super) fn frame_from_stream_server() -> Option<Arc<RenderImage>> {
    use std::io::Read;
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_millis(800))
        .build()
        .ok()?;
    let mut resp = client.get("http://127.0.0.1:3333/").send().ok()?;
    let mut data = Vec::with_capacity(262144);
    let mut chunk = [0u8; 4096];
    while data.len() <= 500_000 {
        let Ok(n @ 1..) = resp.read(&mut chunk) else { break };
        data.extend_from_slice(&chunk[..n]);
        let Some(start) = data.windows(2).position(|w| w == b"\xff\xd8") else { continue };
        if let Some(end) = data[start..].windows(2).position(|w| w == b"\xff\xd9") {
            if let Some(frame) = decode_frame(&data[start..start + end + 2]) {
                return Some(frame);
            }
        }
    }
    None
}

pub(super) fn frame_from_go_ios(udid: &str, cancelled: &dyn Fn() -> bool) -> Option<Arc<RenderImage>> {
    let go_ios = ::engine::domain::sentinel::jbops::go_ios_path()?;
    // Per process: the device window runs alongside the IDE and captures too.
    let tmp_path = std::env::temp_dir().join(format!("xr_tmp_cap_{}.png", std::process::id()));
    let _ = std::fs::remove_file(&tmp_path);
    let mut cmd = std::process::Command::new(go_ios);
    cmd.args([
        "screenshot",
        "--udid",
        udid,
        "--tunnel-info-port=60105",
        &format!("--output={}", tmp_path.display()),
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    run_with_timeout(cmd, GO_IOS_CAPTURE_TIMEOUT, cancelled);
    let frame = std::fs::read(&tmp_path).ok().and_then(|bytes| decode_frame(&bytes));
    let _ = std::fs::remove_file(&tmp_path);
    frame
}

